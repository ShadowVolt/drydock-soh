# What Drydock can do

**Use.** Read this first, before designing, briefing or building anything. Look for the thing here; then try it in the core, which takes minutes; only then call it missing. The tables below are made from the code (`npx tsx packages/tools/scripts/what-drydock-can-do.ts`); this first part is written by hand. The page is long: read this part and search the rest.

## Goals

| Goal | Feature |
|---|---|
| a hull with curves | **bodies:** points, lines (straight, curved, soft, hard, with handles) and areas (flat, one way, smooth, Round), `build/body/`; **Loft** and forms by cross-sections |
| pull, inset, bevel, ring, knife, slide, slice, bridge, shell, taper, twist, bend | the hull tools; Push-pull has an arrow on picked faces, Deform does the last three |
| round or slanted edges | **Bevel** (`bevelEdges`): any number of edges, every corner closed; the texture runs on over it at its true size. On a loft or a mesh a tight spot narrows only itself, an edge between two narrow corners is even, and an edge with no room stays sharp and is named. On a body one width for all edges, or refused with the widest that fits |
| cut one shape with another and change the cut later | **Cut**; a body keeps its cutters |
| many of the same, all following | **linked copies** (Alt+D); the **prop library** for every ship; **Array** in a row or round an axis; Row and Ring for things in rooms |
| both sides alike | **Symmetry** on a part; **Both Sides**, a linked mirror image across the ship that follows every change and move; Mirror Copy; mirror copies for rooms |
| build to measure | **reference pictures** with Set scale; Measure; typed lengths in nearly every drag; Snap to grid, points, edges, faces |
| things that act as one | **groups**, also in groups |
| detail on a hull | Plates, panel lines, trim sheets and strips, decals, lettering, displays |
| a room of any plan | **pieces:** outlines with straight or bent sides, each with a floor and a ceiling of its own height and slope, side by side or above one another; round rooms and domes |
| a room from a model or the hull's inside | **Use a Shape:** the walked space is fitted to it |
| a hull part's whole inside as a room | **From Model**, one click (`makeRoom({ inside })`, `add_room_from_hull`): at any size, floating unless given gravity; it goes with its part |
| a floor with its own gravity | **platforms:** Box, By Corners, Whole Floor, or pulled out of a wall (`add_platform`); Gravity Height, open or held edges; stairs between them carry gravity |
| a bay that fires from somewhere else | **Firing Point**, picked on any part (`setFiringPoint`) |
| a room or a hallway by hand | **point at a room and pull:** see "Rooms by hand" below |
| a hallway | legs straight, curved, sloped, rolled, closed to a ring; it stretches when rooms move |
| to join rooms | Door, Opening and Window of any outline at any angle; Join Rooms; stairs, ladder, ramp, also inside one room; lifts whose stops may face any way |
| a room in a room, one of two, two of one | nested rooms are cut out of the outer one; Merge, Split |
| down that isn't the ship's | gravity by area: flat any way, from or to a point, a line or a curve, square to the floor, none |
| light | bright, dim, dark, sunlit, by area; baked light |
| crew that find their way | crew paths laid and kept; Test a Route |
| ways into the ship, hangars | entrances with ramp, stairs or ladder down to the ground; hangar doors; Try a Ship in It |
| doors of your own | Make a Door from any leaf, with its motion |
| to see and walk it | Preview: walking, flying and fighting by the game's rules; Stand Here |
| to know what is wrong | Launch's checks, with fixes |
| mods in OpenShores and Preview | OSM API 1.3 Mod Manager, portable `.wasm` non-mixin mods (fail-closed sandbox), native mixin mods, and animated `.osmm` v2 skeletal rigs with `.osma` clips |
| ship NPC crew count | **NPC Crew** (`0–120` or **Auto**) in **Systems › Ship**, stored as `#osm1-x-immersive-npcs-crew-n{count}` |
| Linux display mode | native Wayland by default, clean AppImage env stripping, Preview pointer-lock fallback, and **Linux Display › Use XWayland (X11)** in **Tools › Mods… › Advanced** |

## Rooms by hand

`roomGrab` says what is under the pointer, `pullRoom` makes what a pull of it means, and `pullMeans` says so beforehand; the page's hands and Claude's `pull_room_wall` use the same. Each case below is built from an empty ship by mouse, without a typed number, in `packages/app/test/smoke/rooms-by-hand.smoke.test.ts`: look there how it is done.

- **Made by pulling:** bays, hallways (joined and open where they meet something), ledges, raised floors, platforms, slopes with landings, stairs, tiers, balconies; a T and a +; a spiral; a hallway twisted, bent sideways, up or down, and closed to a ring; a room bent to a cylinder walked on its inside or outside.
- **From the shelf and the card:** a room from a hull part by one click; platforms; a ball walked on its inside; a model walked on its outside; a room without walls, only to look into, or seen larger than it is walked; a room upside down over another with a ladder; a room let go inside another; openings to space and skylights that keep to the hull.
- **A hallway with a shape:** cross-sections along it, as a form's (`Run.shape`, `interior/runs/section.rs`); its open ends have that outline. `walled` leaves the ends closed.
- **With the hull's tools:** Tab on a room; `cutPart` on a room's walls makes it larger by the cutter (Cut Out of Room on a shape's card). **Many of one:** Alt+D and Array, all following.
- **Limits:** a hallway closed after half a turn has a seam nobody walks past; bending up and sideways in one pull; a room larger inside than its hull; rooms that move but for lifts, doors and gear.
- **Notes:** the roll of a hallway's leg is in radians in the record, turns are in degrees in the edits. No joint gets a door by itself.

## Try a feature

`DesignDocument`, `commandOfEdits` and `handEdits` of `packages/core-rs/src/api` run any edit below on an empty ship in a few lines and give its notes and refusals. The proofs beside the core's code (`packages/core-rs/rust/src/**/proof/`) are named after what they prove: list them before saying that something can't be done.

## Edits nobody can reach by hand

The core has these 35 and the app's own code never names them. Those marked with a star Claude's tools use.

| Edit | What it does |
|---|---|
| `splitLengthwise(faces, opts)` | * divides flat four-sided faces into strips along the part's length (`strips` of them, 2 to 16, or 'auto', as few as it takes), so that panel lines run straight over a tapering nose or tail instead of zig-zagging across each face's … |
| `dropStaleEntries()` | * CompanionEdit dropStaleEntries(): removes every entry the readers report as stale for the design, and nothing else: the `stale` entries of stationSets() (an override naming a part the design doesn't hold, or one that can't be … |
| `addPart(part)` | * adds a whole part (one newPart made, say) under its own id, which must be free. |
| `transformDesign(matrix)` | * moves, turns or scales the whole design by `matrix`, doors, gear, lifts and turrets included. |
| `replaceGeometry(id, faces, opts)` | * gives part `id` new faces (from the shape builders, say). |
| `flattenParts(ids, opts)` | * flattens the normals of parts `ids`, as the game's Flatten does: each triangle's corners get that triangle's own normal, so every face shows its facets. |
| `projectPartUV(ids, mode, grid, opts)` | * maps the texture onto every face of parts `ids` as the game designer's Project, Cylindrical and Spherical tools do, from the grid plane `grid` (a transform from grid coordinates to the design's; identity is the design's own … |
| `autoUV(faces, opts)` | * lays out the faces' UVs so one texture repeat covers `tileFt` feet (a generator's tileFt, say). |
| `atlasUV(faces, opts)` | * lays the faces out as islands packed onto one 0-1 texture sheet (an atlas), every island at one texel density, `marginPx` (default 8) apart and half that from the sheet's edges. |
| `setUVs(face, uvs)` | * sets one face's UVs exactly, one [u, v] per triangle corner in `tris` order (3 per triangle). |
| `setPaletteSlot(index, slot)` | * sets palette slot `index` (0 to 14) to a texture library id or a custom image. |
| `setTextureKind(id, repeats)` | * texture `id` repeats across faces (a Surface, true) or is laid once (a Picture, false). |
| `resizeStack(texture, size)` | * every layer resampled once to a new size, 1 to 2048 px a side, in any shape. |
| `commitTexture(texture, opts)` | * a texture's layers drawn to its sheet as the game will show it: |
| `stripUV(faces, strip, opts)` | * lays the faces along one strip of a repeating texture, U running on across their shared edges. |
| `makeDoorFromPart(id, opts)` | * turns part `id` (a Mesh, say) into a door whose Closed state is its faces, as the game's Make Door does. |
| `addDoor(faces, opts)` | * adds a door whose Closed state is `faces` and whose Open state is empty. |
| `addLandingGear(faces, opts)` | * adds landing gear whose Extended state is `faces`, stored Extended, with an empty Retracted state. |
| `addScreenPlate(screen, opts)` | * adds screenPlate(screen, opts) as a Mesh part in `group`. |
| `addRoom(spec, opts)` | * adds a room, with inner faces only and its room void set in from them: a box { box: [min, max] }, or { footprint, floor, ceiling } with a polygon of [x, y] corners and the ceiling a height or a sloped plane { z, slopeX, slopeY }. … |
| `addBarrierBox(min, max, opts)` | * adds an invisible Barrier part filling the box min..max, in `opts.group` when given. |
| `generateRoomVoid(roomId)` | * rebuilds room `roomId`'s room void from its walls, floor and ceiling. |
| `editRoom(roomId, spec)` | * reshapes room `roomId` to `spec` (as addRoom takes it) and regenerates its room voids in the same undo step. |
| `addLift(spec, opts)` | * adds a lift: its Car and RoomVoid state meshes (LIFT_STATES) are `spec.car` and `spec.roomVoid`, given in the lift's own frame (where they stand at offset (0, 0, 0)), and each of `spec.stops` is a stop, { name, offset } or { … |
| `setLiftStops(liftId, stops)` | * replaces lift `liftId`'s stops with `stops`, as addLift takes them; they read back in name order. |
| `addDoorBetween(roomA, roomB, at, opts)` | * adds a working door between rooms `roomA` and `roomB` (or, with { hull: true }, between room A and the Hull part `roomB`) at a point on their shared wall: the opening, the door, its switches, its doorway void and a walk path … |
| `addBoardingRamp(hatch, spec)` | * makes hull door `hatch`'s open stair a ramp the game boards: its floor (a barrier), its room void, the mouth (the door's Open-state hull void, ending where the ramp's floor meets the ground and grown past the collision padding) … |
| `addRampPath(hatch, spec)` | * lays the crew path down hull door `hatch`'s ramp (the door's own walk path to the top of the stair, then legs over the treads and the ground, tied to its Open state). |
| `addWindscreen(where, at, opts)` | * the window a seat needs. |
| `generateWalkPaths(opts)` | * builds a joined walk-path network through the rooms and doors to every station, berth and post. |
| `scaleShip(s)` | * scales the whole ship by `s` about the origin, its allocations and reference pictures with it, in one step. |
| `addSectionLoft(spec, opts)` | * lofts a hull section as sectionLoft(spec) does and adds it as a new part, a Hull ('Hull', the default: it blocks walking and holds the ship's volume) or a Mesh (type 'Mesh'), in group `group`; or, with `replace`, gives that … |
| `pairRooms(a, b)` | * makes two rooms twins across the ship's middle, each the other's mirror image. |
| `placeRoom(lib, prop, at, opts)` | * places a saved room. |
| `setPropFoot(prop, foot)` | * where the prop stands on what is under it, a frame in the prop's own frame with +z up out of its base; null for the box round it. |

## In the app

### Files

| Action | What it does | Where |
|---|---|---|
| New | Starts a new design in a new tab. |  |
| Open | Opens a design in a new tab, or shows the tab where it is already open. |  |
| Open in New Window | Opens a design in another window. | Ctrl+click in the project list |
| Open Folder | Chooses the project folder the design list shows. |  |
| Import | Imports an OBJ, glTF or STL model with a preview: the file's origin lands on the 3D cursor, as one undo step. | File › Import… |
| Export | Writes the selected parts or the whole design to an OBJ or GLB file for other 3D tools. | File › Export… |
| Save | Saves the design. |  |
| Save As | Saves the design under a new name. |  |
| Ship Properties | Opens the Systems tab at the ship's name, description, kind and streamlining. | File › Ship Properties |
| Finalize | Opens Finalize in the Launch tab. | File › Finalize… |
| Save to Library | Sends the final copy of the design to your game library through the library hook. | File › Save to Library… |
| Restore Notes | Lists the copies of ships' rooms, names and notes that Drydock keeps on this PC, and puts the one you select into the open design as one undo step. | File › Restore Notes… |
| Close Tab | Closes this tab, asking first if there are unsaved changes. |  |

### Other

| Action | What it does | Where |
|---|---|---|
| Next Problem | Goes to the next place where something is wrong with the ship: the camera moves there, and the place is marked. |  |
| Previous Problem | Goes to the previous place where something is wrong with the ship. |  |
| Preferences | Opens the Preferences window: the keys and mouse buttons, files, Claude and units. | Edit › Preferences… |
| Search | Opens a search of every action and its key at the pointer. | Edit › Search… |
| Place 3D Cursor | Puts the 3D cursor on the surface under the pointer, or on the ground where there is none, passing through hidden parts. | Object › 3D Cursor or Mesh › 3D Cursor ({key:snap.menu}) |
| 3D Cursor Menu | Opens the 3D Cursor menu at the pointer: | Object › 3D Cursor, or Mesh › 3D Cursor |
| Cursor to Selected | Puts the 3D cursor at the center of the selected parts, or in edit mode of the selected points, edges or faces. | Object › 3D Cursor › Cursor to Selected, or Mesh › 3D Cursor › Cursor to Selected |
| Cursor to World Origin | Puts the 3D cursor at the world origin. | Object › 3D Cursor › Cursor to World Origin, or Mesh › 3D Cursor › Cursor to World Origin |
| Cursor to Grid | Moves the 3D cursor to the nearest grid crossing on all three axes. | Object › 3D Cursor › Cursor to Grid, or Mesh › 3D Cursor › Cursor to Grid |
| Selection to Cursor | Moves the selected parts so their center sits on the 3D cursor, keeping their places to each other, as one undo step. | Object › 3D Cursor › Selection to Cursor, or Mesh › 3D Cursor › Selection to Cursor |
| Pivot: Median Point | Turns and resizes about the center of the selection, or in edit mode the mean of the selected points. | Pivot in the header over the view |
| Pivot: Individual Origins | Turns and resizes each selected part about its own center, or in edit mode each group of touching selected faces about its own center. | Pivot in the header over the view |
| Pivot: 3D Cursor | Turns and resizes about the 3D cursor. | Pivot in the header over the view |
| Pivot: Active Element | Turns and resizes about the active part, or in edit mode the active point, edge or face. | Pivot in the header over the view |
| Orientation: Global | X, Y and Z are the world's axes. | Orientation in the header over the view |
| Orientation: Local | X, Y and Z follow a linked copy's own axes as it was turned; any other part's are the world's. | Orientation in the header over the view |
| Orientation: Normal | In edit mode Z points out of the selected faces; on parts it works as Local. | Orientation in the header over the view |
| Make Door | Makes the selected Mesh or Hull parts into one door, with all its motion states, its doorway void, walk path and switches, as one undo step. | Moving Parts › Door › Make Door |
| Edit Motion | Opens the selected door's motion, size, access and sides in a panel, as they are now. | Moving Parts › Door › Edit Motion… |
| Play Door | Plays the selected door from Closed to Open and back in the view, one stored state every 50 ms as the game moves it. | Moving Parts › Door › Play Door |
| Make Landing Gear | Makes the selected Mesh or Hull parts into one landing gear that folds, a piece each. | Moving Parts › Landing gear › Make Landing Gear |
| Edit Gear Motion | Opens the selected landing gear's timeline, pieces and moves in the panel. | Moving Parts › Landing gear › Edit Motion… |
| Play Gear | Plays the selected landing gear from Landed to Flying and back in the view, one stored state every 50 ms as the game moves it. | Moving Parts › Landing gear › Play Gear |
| Remove Gear Pieces | Hides the selected landing gear and gives you its landed pieces as Mesh parts, for any modeling tool, as one undo step. | Moving Parts › Landing gear › Remove Gear Pieces |
| Restore Gear Pieces | Puts what was taken out of a landing gear back into it, as it is now, and makes the gear's states again, as one undo step. | Moving Parts › Landing gear › Restore Pieces |
| Add Gear Pieces | Adds the Mesh or Hull parts selected beside a landing gear, or beside its taken-out parts, as new pieces of it, as one undo step. | Moving Parts › Landing gear › Add Pieces |
| Mirror Gear | Makes the same landing gear on the other side of the ship, or brings the one it made before up to date, as one undo step. | Moving Parts › Landing gear › Mirror Gear |
| Make Turret | Makes the selected Mesh or Hull parts into one turret, a base that turns and a gun that tilts on it. | Moving Parts › Turret › Make Turret |
| Edit Turret | Opens the selected turret's panel: where it turns and fires, its gunner, and a ring and an arc in the view that turn the gun. | Moving Parts › Turret › Edit Turret |
| Detach Turret Base | Takes the base out of the selected turret as a Mesh part, for any modeling tool, as one undo step. | Moving Parts › Turret › Detach Base |
| Detach Turret Gun | Takes the gun out of the selected turret as a Mesh part, for any modeling tool, as one undo step. | Moving Parts › Turret › Detach Gun |
| Use as Turret Base | Puts the selected Mesh or Hull parts into the selected turret as its base, as one undo step. | Moving Parts › Turret › Use as Base |
| Use as Turret Gun | Puts the selected Mesh or Hull parts into the selected turret as its gun, as one undo step. | Moving Parts › Turret › Use as Gun |
| Make Prop | In the prop library, makes the selected parts one new prop, with a door's helpers brought along, as one undo step. | Object › Prop › Make Prop |
| Update Prop | In the prop library, makes a prop of the selection: the parts of one prop, with any free parts to add. | Object › Prop › Update Prop |
| Dissolve Prop | In the prop library, ends the selected prop: its parts stay as plain parts, as one undo step. | Object › Prop › Dissolve Prop |
| Make Local | Cuts the link between each placed prop in the selection and the library: its parts stay as they are, as plain parts, and stop following library changes. | Object › Prop › Make Local |
| Revert Overrides | Gives the selected placed parts the library's paint and shape again, as this design last read the library. | Object › Prop › Revert Overrides |
| Open Prop Library | Opens the project's prop library, Props.SoH, in a tab of its own. | File › Prop Library › Open Prop Library |
| Reload Library | Reads the prop libraries this design's placed props come from again, and brings the props the library changed up to date, as one undo step. | File › Prop Library › Reload Library |
| Relocate Library | Asks where a prop library went when the design can't find it, then links the placed props to the file you choose, as one undo step. | File › Prop Library › Relocate Library… |
| Repeat Last | Does the last action again (a duplicate, an Add, a paste, a join, a separate, a hide, Selection to Cursor), or the last move, turn or resize of parts again on the parts selected now, about the pivot as it is now. | Edit › Repeat Last |
| Continuous | Lets edges go through the selected points in one curve. | Mesh › Shape › Continuous |
| Corner | Ends the edges at the selected points, so that the shape can break there. | Mesh › Shape › Corner |
| Straight | Makes the selected edges straight. | Mesh › Shape › Straight |
| Curved | Curves the selected edges through their points, in the direction of the edges they go on into. | Mesh › Shape › Curved |
| Soft | Lets the faces on both sides of the selected edges run into each other, with no crease to be seen. | Mesh › Shape › Soft |
| Hard | Makes the selected edges sharp, straight or curved. | Mesh › Shape › Hard |
| Flat | Levels the selected faces: their points move onto one plane, and edges that bulge out of it get straight. | Mesh › Shape › Flat |
| Single Curve | Bends the selected faces one way and keeps them straight the other, like the side of a barrel. | Mesh › Shape › Single Curve… |
| Smooth | Curves the edges of the selected faces and softens those between them. | Mesh › Shape › Smooth |
| Turn Diagonal | Parts the selected faces of two triangles along their other diagonal. | Mesh › Shape › Turn Diagonal |
| Switch to Slide | While a move of points or edges runs, slides them along the edges and faces beside them instead. |  |
| Even Slide | During a slide, keeps every point as far from the end of its way as the first one, so the edges take the shape of those they slide toward. |  |
| Flip Slide | During a slide, keeps every point as far from the end on the other side as the first one, so the edges take the shape of those over there. |  |
| Clamp Slide | During a slide, lets the points go past the ends of their way, or stops them there again. |  |
| Snap | Turns snapping on or off for moves. | Snap in the header |
| Snap to Grid Step | Moves go in steps. | Snap in the header |
| Snap to Point | Moves stop at the points of other parts, and at those of the same part that are not moving. | Snap in the header |
| Snap to Edge | Moves stop at edges. | Snap in the header |
| Snap to Face | Moves stop on the face under the pointer. | Snap in the header |
| Snap with Closest Point | Puts the point of the selection nearest the target on it. | Snap in the header |
| Snap with Pivot | Puts the pivot on the target. | Snap in the header |
| Proportional Editing | While on, points near the selected ones follow a move, a turn or a resize, less the farther away they are. | Proportional in the header |
| Connected Only | Measures the distance over the surface, so points close by on another piece stay where they are. | Connected Only in the header's Proportional menu |
| Falloff Menu | Opens the falloff menu: how the change fades with the distance. |  |
| Falloff: Smooth | Fades gently at both ends, for a soft bump. | {key:proportional.menu}, or Proportional in the header |
| Falloff: Sphere | Fades like the side of a ball: full and round, with a steep edge. | {key:proportional.menu}, or Proportional in the header |
| Falloff: Root | Stays strong for most of the way, with a sharp point in the middle. | {key:proportional.menu}, or Proportional in the header |
| Falloff: Sharp | Fades fast, for a thin spike. | {key:proportional.menu}, or Proportional in the header |
| Falloff: Linear | Fades evenly, for a cone. | {key:proportional.menu}, or Proportional in the header |
| Falloff: Constant | Moves everything in reach by the same amount. | {key:proportional.menu}, or Proportional in the header |
| Cut | Cuts the lines you drew into the part. | Apply in the options |
| Lock Line to X | Holds the next line of the knife to the x axis. |  |
| Lock Line to Y | Holds the next line of the knife to the y axis. |  |
| Lock Line to Z | Holds the next line of the knife to the z axis. |  |
| Undo History | Lists the design's undo steps, Claude's marked, with the one it is at now. | Edit › Undo History… |
| Next Tab | Shows the next design tab, and the first after the last. | Tab strip |
| Previous Tab | Shows the previous design tab, and the last before the first. | Tab strip |
| Tool Set 1 | Shows Materials on Surface, Layout on Interior, or Volumes and modules on Systems. | First name in the row over the view |
| Tool Set 2 | Shows Detailing on Surface, Furnish on Interior, or Ship on Systems. | Second name in the row over the view |
| Tool Set 3 | Shows Crew on Interior. | Third name in the row over the view |
| Floor Up | Shows the next floor up, by the heights of the rooms' floors. | View › Floor Up |
| Floor Down | Shows the next floor down, by the heights of the rooms' floors. | View › Floor Down |
| Walk Forward | Moves the camera the way it looks, while held. |  |
| Walk Back | Moves the camera back from the way it looks, while held. |  |
| Walk Left | Moves the camera to the left, while held. |  |
| Walk Right | Moves the camera to the right, while held. |  |
| Walk Up | Moves the camera straight up, while held. |  |
| Walk Down | Moves the camera straight down, while held. |  |
| Walk Faster | Moves three times faster while held. |  |
| Keep View | Ends the walk and keeps the view where it is. | Left click while walking |
| Restore View | Ends the walk and puts the camera back where it was. | Right click while walking |
| Show Source View | Shows each texture painted in layers as its layers make it, in full color. | Source in the header |
| Show Game View | Shows each texture painted in layers as the game gets it: the sheet from the last commit. | Game in the header |
| Commit | Draws the layers of each texture that has changed onto its sheet, as one undo step. | Commit in the header |
| Start Layers | Paints the selected texture in layers: its picture becomes the bottom layer, with an empty paint layer above it. | Start Layers in the Layers panel |
| Add Layer | Adds an empty paint layer above the selected layer, as one undo step. | Add Layer in the Layers panel |
| Add Fill Layer | Adds a layer of one color above the selected layer, as one undo step. | Add Fill Layer in the Layers panel |
| Add Image Layer | Adds an image file as a layer above the selected layer, as one undo step. | Add Image Layer in the Layers panel |
| Duplicate Layer | Copies the selected layer, with its settings, just above it, as one undo step. | Duplicate Layer in the Layers panel |
| Delete Layer | Deletes the selected layer, as one undo step. | Delete Layer in the Layers panel |
| Move Layer Up | Moves the selected layer up one place, as one undo step. | Move Layer Up in the Layers panel |
| Move Layer Down | Moves the selected layer down one place, as one undo step. | Move Layer Down in the Layers panel |
| New Trim Sheet | Opens the form for a sheet of strips that many faces share. | New over the list of textures, then Trim Sheet… |
| New Display | Opens the form for a console or wall display. | New over the list of textures, then Display… |
| New Text | Opens the form for a line of lettering on the selected texture. | New over the list of textures, then Text… |
| Map to Last Strip | Lays the selected faces along the strip you mapped last, flipped and turned as set there, as one undo step. | Map beside a strip in the UV editor, or Follow Strip in the Unwrap menu |
| Use as Trim Sheet | Opens the strips of the selected texture for editing in the UV editor. | Use as Trim Sheet or Edit Strips under the list of textures, or on a texture's menu |
| Map to Best Strips | Lays each run of the selected faces along the strip that fits its height best, as one undo step. | Map to Best Strips under the strips in the UV editor |
| Try Other Strips | Makes another choice of strips in place of the one Map to Best Strips just made. | Try Other Strips under the strips in the UV editor |
| Select Face Run | Selects the rest of the run each selected face is in: on along the wall, round corners and across parts, as far as the faces stay as high. | Select Face Run under the strips in the UV editor, or Face Run in the Select menu |

### Undo

| Action | What it does | Where |
|---|---|---|
| Undo | Takes back the last change. |  |
| Redo | Puts back the change you took back. |  |

### The view

| Action | What it does | Where |
|---|---|---|
| Frame All | Fits the whole design in the view. |  |
| Frame Selected | Fits the selected parts in the view. |  |
| Front View | Looks at the bow. |  |
| Back View | Looks at the stern. |  |
| Right View | Looks at the starboard side. |  |
| Left View | Looks at the port side. |  |
| Top View | Looks down from above, bow up. |  |
| Bottom View | Looks up from below, bow up. |  |
| Perspective / Orthographic | Switches between perspective and orthographic. |  |
| Opposite Side | Shows the opposite side of the current view. |  |
| Orbit | Turns the view around the design. |  |
| Pan | Slides the view sideways. |  |
| Zoom In | Zooms in: the wheel toward the pointer, a key about the view's center. |  |
| Zoom Out | Zooms out: the wheel from the pointer, a key from the view's center. |  |
| Context Menu | Opens the Object menu at the pointer in object mode, or the Mesh menu in edit mode. |  |
| Local View | Shows the selected parts alone, framed; pressed again, shows every part with the view as it was. | View › Local View |
| As in Game | Switches between solid and the ship as the game draws it: each room by its own light, with glowing windows and working screens. | View › As in Game, or As in Game over the view |
| Ship State | Shows the ship as in the game at rest, flying, in warp or a wormhole, damaged or with its shields up, and sets what the alert screens show. | View › Ship State…, or the button beside As in Game over the view |
| Form | Switches between solid and the shape alone: one gray for everything, light that comes along as the view turns, and a dark line where the surface bends. | View › Form, or Form over the view |
| Wireframe | Switches between solid and wireframe: each part's edges with no faces. | View › Wireframe, or Wireframe over the view |
| X-Ray | Turns X-Ray on or off: the faces drawn see-through, and clicks and boxes take the parts behind too. | View › X-Ray, or X-Ray over the view |
| Face Orientation | Turns Face Orientation on or off: the back of every face in red, where the game draws nothing. | View › Face Orientation, or Face Orientation over the view |
| Center Cursor and Frame All | Puts the 3D cursor back at the world origin and fits the whole design in the view. | View › Center Cursor and Frame All |
| Save View as Image | Saves the view as a PNG, drawn as you see it with the 3D cursor and outlines in. | View › Save View as Image… |
| Animate Effects | Plays the surface effects as the game does, six frames a second, or pauses them on their first frame. | View › Animate Effects, or Play in the header of the Surface tab |
| View Pie | Opens the view pie around the pointer, as Blender's View pie: | View › View Pie… |
| Floor View | Turns the floor view on or off: the view is cut {length:floorCut} above the floor under the view's center, so its walls read as a plan, and the floors below stay in view. | View › Floor View |
| Height Cut | Turns the height cut on or off: everything above a height is cut away from the view, set in the strip over the view by typing or with its slider. | View › Height Cut |
| Clipping Box | Then drag a rectangle in the view: only what lies inside it is drawn and can be clicked, and the box stays put as the camera moves. | View › Clipping Box |
| Stand Here | Puts the camera at eye height over the floor point, looking level the way the view faced, in perspective. | View › Stand Here, then a click on a floor |
| First-Person View | Walks or flies the camera through the ship, as Blender's Walk Navigation: | View › First-Person View |
| Play | Runs the ship by the game's own rules, so you can walk through it: walls stop you, doors open, ladders and lifts work. | View › Preview |
| Show Game Parts | Shows the parts only the game reads, inside and on the hull, each kind in a color of its own: walkable spaces, crew paths, barriers, hull voids, see-through hull and switch points. | View › Show Game Parts |

### Selecting

| Action | What it does | Where |
|---|---|---|
| Select | Selects the part under the cursor. |  |
| Add to Selection | Adds the part to the selection, or takes it out. | Shift+{key:select.click} |
| Select Behind | Selects the part behind the one selected. | {key:select.click} again in the same place |
| Show Part Name | Names the part under the cursor. | Hover |
| Toggle Edit Mode | Switches between object mode and edit mode for the selected part. |  |
| Point Select | Selects points. |  |
| Edge Select | Selects edges. |  |
| Face Select | Selects faces. |  |
| Select Loop | Selects the loop through the edge nearest the pointer. |  |
| Add Loop to Selection | Adds the loop through the edge nearest the pointer to the selection. |  |
| Box Select | Draws a box with the next drag: what is inside it and in sight is added to the selection. |  |
| Box Deselect | Draws a box with the next drag: what is inside it and in sight is taken out of the selection. |  |
| Drag Select | Draws a box: what is inside it and in sight replaces the selection. | {drag:select.click} from empty space |
| Tweak | With the Select tool, selects the part and moves it. | {drag:select.click} a part, or selected points, edges or faces |
| Select All | Selects everything: every part, or in edit mode every point, edge or face. |  |
| Select None | Clears the selection. |  |
| Invert Selection | Selects what was not selected, and clears what was. |  |
| Select Similar | Selects faces like the selected ones, by paint, material or every setting. |  |
| Select Linked | Selects the parts that share a material with the active part. |  |
| Select More | Grows the selection by one ring, as Blender does with Face Step on: points and edges grow to everything on the faces around them, faces to the faces that share a point. | Mesh › Select More |
| Select Less | Shrinks the selection by one ring: takes away a selected element when a face around it has something not selected. | Mesh › Select Less |
| Select Panel Lines | Selects the panel lines of the selected hull without the hull, to paint or change them alone. | Object › Panel Lines › Select Panel Lines |
| Enter Group | Goes inside a group, where a click takes one thing of it; {key:tool.cancel} or a click elsewhere leaves. | Two clicks of {key:select.click} in place |

### Edit mode

| Action | What it does | Where |
|---|---|---|
| Merge | Merges the selected points: at their center, at the first or last selected, each joined group at its own center, or those closer than a length. | Mesh › Merge… |
| Delete | Opens the Delete menu: | Mesh › Delete… |
| Dissolve | Dissolves the selected points, edges or faces: the faces round them join, keeping their outline. | Mesh › Dissolve…, or Dissolve in the Delete menu |
| Correct UVs | While on, {key:transform.move}, {key:transform.rotate} and {key:transform.scale} slide the points over the texture instead of stretching it with them. | Options in the header, then Correct UVs |
| Hide Selected | Hides the selected points, edges or faces, as one undo step: a point or edge hides every face using it. | Mesh › Show/Hide › Hide Selected |
| Hide Unselected | Hides the faces the unselected elements use, as one undo step. | Mesh › Show/Hide › Hide Unselected |
| Show Hidden | Shows the part's hidden faces again and selects them, as one undo step. | Mesh › Show/Hide › Show Hidden |
| Separate | Opens the Separate menu. | Mesh › Separate… |
| Extrude | Extrudes the selected faces or edges (in points mode, the edges between selected points): they follow the pointer until a click puts them down, and the axis keys, typed values and Ctrl snapping work as for a move. | Mesh › Extrude |
| Shade Smooth | Lights the selected faces as one smooth surface. | Mesh › Shading › Shade Smooth |
| Shade Flat | Lights each selected face by itself, with a clear edge all around it. | Mesh › Shading › Shade Flat |
| Mark Sharp | Makes the selected edges look sharp, however little they bend, and later edits keep them sharp. | Mesh › Shading › Mark Sharp |
| Clear Sharp | Makes the light run smoothly over the selected edges, however far they bend, and later edits keep them smooth. | Mesh › Shading › Clear Sharp |
| Join Faces | Makes the selected faces one face, which you then select, push, cut and paint as one. | Mesh › Join Faces |
| Join Flat Faces | Makes one face of every flat area with one look on the part you are editing. | Mesh › Join Flat Faces |
| Show Triangles | Draws the lines inside faces, which edit mode hides, or hides them again. | Mesh › Show Triangles, or Options in the view's header |
| Slide | Slides the selected points along an edge, or the selected edges along the faces beside them. | Mesh › Slide |
| Seams | Opens the Seams menu: mark or clear seams on the selected edges for the next unwrap, or mark them by angle or along the islands. | Seams in the UV editor |

### Parts

| Action | What it does | Where |
|---|---|---|
| Delete | Deletes the selected parts, as one undo step. | Object › Delete |
| Duplicate | Copies the selected parts, and the copies follow the pointer until a click puts them down. | Object › Duplicate |
| Duplicate Linked | Copies the selected Hull and Mesh parts as linked duplicates, which share one surface: a change to the shape or paint of one changes them all, each in its own place. | Object › Duplicate Linked |
| Mirror Copy | Copies the selected parts to the other side so that their text and pictures read right there. | Object › Mirror Copy |
| Unlink | Takes the selected linked duplicates out of their group: each keeps its shape and is changed on its own from then on. | Object › Unlink |
| Hide Selected | Hides the selected parts with the game's own hide flag, saved in the file, as one undo step. | Object › Show/Hide › Hide Selected |
| Hide Unselected | Hides every shown part but the selected ones, as one undo step. | Object › Show/Hide › Hide Unselected |
| Show Hidden | Shows every hidden part again and adds them to the selection, as one undo step. | Object › Show/Hide › Show Hidden |
| Lock Selected | Locks the selected parts with the game's own lock flag, as one undo step. | Object › Show/Hide › Lock Selected |
| Unlock All | Unlocks every locked part, as one undo step. | Object › Show/Hide › Unlock All |
| Copy | Copies the selected parts to Drydock's own clipboard, which every Drydock window can paste from. | Edit › Copy |
| Paste | Pastes the copied parts with their center on the 3D cursor, as one undo step, and selects them. | Edit › Paste |
| Paste as Plain Copy | Pastes the copied parts as Paste does, but always as plain parts: props copied from the prop library come without their link to it. | Edit › Paste as Plain Copy |
| Join | Joins the selected Hull and Mesh parts into the active one, as one undo step. | Object › Join |
| Separate by Loose Parts | Splits each selected Hull or Mesh part into one part for each loose piece (faces sharing no corner), as one undo step. | Object › Separate by Loose Parts |
| Join Flat Faces | Makes one face of every flat area with one look on each selected Hull and Mesh part. | Object › Join Flat Faces |
| Group | Makes one group of the selected parts and asks for its name. | Object › Group… |
| Ungroup | Takes the selected group apart. | Object › Ungroup |
| Detach from Hull | Takes the panel lines off their hull: they stay where they are when it moves, and a click takes them by themselves. | Object › Panel Lines › Detach from Hull |
| Attach to Hull | Makes the selected Mesh or Decal parts panel lines of the hull they lie on: one click takes both, and they follow every change of it. | Object › Panel Lines › Attach to Hull |

### Moving, turning, resizing

| Action | What it does | Where |
|---|---|---|
| Move | Moves the selected parts, or in edit mode the selected points, edges or faces. |  |
| Rotate | Turns the selected parts, or in edit mode the selected points, edges or faces. |  |
| Scale | Resizes the selected parts, or in edit mode the selected points, edges or faces. |  |
| Constrain to X | Keeps the move, turn or resize to the x axis of the header's orientation; pressed again, to the other orientation's; a third time, it frees it. |  |
| Constrain to Y | Keeps the move, turn or resize to the y axis of the header's orientation; pressed again, to the other orientation's; a third time, it frees it. |  |
| Constrain to Z | Keeps the move, turn or resize to the z axis of the header's orientation; pressed again, to the other orientation's; a third time, it frees it. |  |
| Exclude X | Keeps the move or resize off the x axis, to the other two, in the header's orientation; pressed again, in the other orientation; a third time, it frees it. |  |
| Exclude Y | Keeps the move or resize off the y axis, to the other two, in the header's orientation; pressed again, in the other orientation; a third time, it frees it. |  |
| Exclude Z | Keeps the move or resize off the z axis, to the other two, in the header's orientation; pressed again, in the other orientation; a third time, it frees it. |  |
| Type Amount | Types an exact amount. | Digits, -, . and Backspace |
| Snap | Snaps to steps while held: a move by the snap step and a turn by 15 degrees. | Hold Ctrl |
| Fine Steps | Gives fine steps: while it is held, the pointer counts a tenth of its travel. | Hold Shift |
| Confirm | Keeps the change. | Left click |
| Cancel | Puts the parts, or the points, back where they were. | Right click |
| Drag Handle | Moves, turns or resizes along that axis; the release keeps the change. | {drag:select.click} a handle |
| Increase Radius | Makes proportional editing reach farther. | Wheel during the move |
| Decrease Radius | Makes proportional editing reach less far. | Wheel during the move |

### Tools

| Action | What it does | Where |
|---|---|---|
| Select Tool | Shows no handles. | Select |
| Move Tool | Shows arrows that move the selected parts, or in edit mode the selected points, edges or faces, along an axis. | Move |
| Rotate Tool | Shows rings that turn the selected parts, or in edit mode the selected points, edges or faces, about an axis. | Rotate |
| Scale Tool | Shows boxes to resize the selected parts, or in edit mode the selected points, edges or faces, along an axis, with a white circle around them to resize them evenly. | Scale |
| Measure | Drag, or click two points, to measure the distance between them. | Measure on the tool shelf |
| Measure Angle | With the measure tool, gives the angle at the second point. | {key:select.click} a third point |
| Annotate | Drag in the view to draw a stroke over the image under the pointer, or on a plane facing you through the middle of the view. | Annotate on the tool shelf |
| Eraser | Takes out every sketch stroke a drag crosses, as one undo step. | Eraser on the tool shelf, or Ctrl+{drag:select.click} with Annotate |
| Loft | Starts a new hull form at the 3D cursor and shows its sections beside the view. | Loft on the tool shelf |
| Tool Menu | Opens the tool menu at the pointer: |  |
| Tools | Opens a hull tool's options beside the view, with a preview of the change. | The tool shelf, the Tools menu, right click ({key:view.contextMenu}) or the tool menu ({key:tool.menu}) |
| Cancel Tool | Calls off what a tool is doing: a stroke or a box being drawn, B's wait, the measure's points, Set scale…, Loft's clicks in the view (mid-drag, the section goes back) or an open hull tool. |  |
| Apply Tool | Applies the open hull tool with the values it shows, as one undo step. | Apply in the options |
| Loop Cut | Opens Loop cut: hover an edge to see the loop and turn the wheel for more loops. | Loop cut on the tool shelf or in Tools |
| Push-Pull | Opens Push-pull on the selected faces: drag the arrow to pull them straight out or push them in, and let go to keep it. | Push-pull on the tool shelf or in Tools |
| Inset | Opens Inset on the selected faces: drag the white dot inward to widen the border, and let go to keep it. | Inset on the tool shelf or in Tools |
| Bevel | Opens Bevel on the selected edges: drag the white dot away from the edge to widen the bevel, and let go to keep it. | Bevel on the tool shelf or in Tools |
| Knife | Opens the Knife: click points, edges or faces to draw lines over the part, then {key:knife.cut} cuts them in. | Knife on the tool shelf or in Tools |

### Adding

| Action | What it does | Where |
|---|---|---|
| Add Menu | Opens the Add menu at the pointer, on Model and Interior: the shapes, furniture, Loft, Kit Piece and Prop. | the Add menu in the menu bar |
| Box | Adds a box 2 m a side, centered on the 3D cursor, as one undo step. | Add › Box |
| Wedge | Adds a wedge 2 m a side, centered on the 3D cursor and rising toward +Y, as one undo step. | Add › Wedge |
| Cylinder | Adds a cylinder 1 m in radius and 2 m tall, centered on the 3D cursor, as one undo step. | Add › Cylinder |
| Cone | Adds a cone 1 m in radius and 2 m tall, centered on the 3D cursor, as one undo step. | Add › Cone |
| Sphere | Adds a sphere 1 m in radius, centered on the 3D cursor, as one undo step. | Add › Sphere |
| Capsule | Adds a capsule 0.5 m in radius and 2 m tall, centered on the 3D cursor, as one undo step. | Add › Capsule |
| Torus | Adds a torus with a 1 m ring and a 0.25 m tube, centered on the 3D cursor, as one undo step. | Add › Torus |
| Kit Piece | Asks for a library design, then places its first kit piece with the bottom of its box on the 3D cursor, as one undo step. | Add › Kit Piece |
| Prop | Places a prop from the project's prop library, linked to the library, as one undo step. | Add › Prop |
| Furniture | Places a piece of Drydock's furniture set, as plain parts, in one undo step. | Add › Furniture |
| As Mesh | Ticks or unticks adding the next shapes as Mesh parts, which are detail and don't count toward the hull volume. | Add › As Mesh |

### Loft

| Action | What it does | Where |
|---|---|---|
| Move Section | While a form is new: a ring dragged along it moves its section; the side dots set its width, the top and bottom dots its height, the middle dot its center height. | {drag:select.click} a loft's ring or dots |
| Delete Section | While a form is new: takes that section out of it. | The x on a section's row in the form's card |

### Help

| Action | What it does | Where |
|---|---|---|
| Keys and Mouse | Lists every key and mouse action. |  |
| Connect AI Assistant | Lets Claude Code work on the design in the active tab of the window you used last, and shows the command that connects it. | Help › Connect AI Assistant… |
| About Drydock | Shows Drydock's version and build, its licenses, the credits and the notices for the code it bundles. | Help › About Drydock |
| Welcome | Shows the welcome from the first start again, in an empty window. | Help › Welcome |
| Getting-Started Guide | Opens the getting-started guide in a window of its own. | Help › Getting-Started Guide |
| Guide | Opens the whole guide in a window of its own, with its list of pages and a search. | Help › Guide |
| Copy Diagnostics | Shows facts about Drydock, this computer, the open design in numbers and the last errors, for a bug report. | Help › Copy Diagnostics… |
| Open Log Folder | Opens the folder of the error log, which stays on this computer. | Help › Open Log Folder |
| Building Guide | Shows or hides the guide at the side: the steps for building a whole ship, from the first references to the test in the game. | Help › Building Guide |
| Claude | Shows or hides your own Claude Code in a pane at the bottom of the window. | Help › Claude |
| Check for Updates | Asks whether there is a newer version of Drydock. | Help › Check for Updates… |

### Preview

| Action | What it does | Where |
|---|---|---|
| Walk Forward | Walks forward, while held. |  |
| Walk Back | Walks backward, while held. |  |
| Walk Left | Steps to the left, while held. |  |
| Walk Right | Steps to the right, while held. |  |
| Run | Runs instead of walking, while held. |  |
| Move Up | On a ladder, in water or without gravity, moves up while held. |  |
| Move Down | On a ladder, in water or without gravity, moves down while held. |  |
| Jump or Brake | Jumps. |  |
| Crouch | Crouches while held. |  |
| Sit Down | Sits down, or stands up again. |  |
| Lie Down | Lies down, or stands up again. |  |
| Keep Walking | Keeps you walking forward with no key held. |  |
| Use Door or Ladder | Opens or closes the door you look at. |  |
| Suit Light | Turns the light of your suit on or off. |  |
| Open or Close Door | Opens or closes the door whose button you look at. |  |
| Lock or Unlock Door | Locks or unlocks the door whose button you look at. |  |
| Brighter Room Lights | Turns up the lights of the room you are in. |  |
| Darker Room Lights | Turns down the lights of the room you are in. |  |
| Choose Lift Stop | In a lift, sends it to the stop with that number. |  |
| Free Cursor | Frees the cursor so you can use the panels while the ship runs on, or takes it back. |  |
| Free Cursor (Hold) | Frees the cursor for as long as you hold it. |  |
| Change Ship Location | Changes where the ship is: on the ground, in space, in the air or under water. |  |
| Instant Power | Turns the ship's power on or off. |  |
| Landing Gear Up or Down | Folds or lowers all the landing gear at once. |  |
| Level Out | While you float tilted in space, turns you level with the ship, still facing the same way, for as long as you hold it. |  |
| First or Third Person | Changes between your own eyes and a camera behind you. |  |
| Change Body | Changes between the body of the game's default human and that of your own character, whose file you choose in Preferences › View. |  |
| Change Key Set | Changes between the game's two sets of keys, Classic and Modern. |  |
| Restart | Starts again from where you are, in the design as it is now. |  |
| Leave Preview | Leaves Preview, with the view as it was before. |  |
| Leave Here | Leaves Preview with the view where you are, and selects the part you look at. |  |
| Crew List | Opens or closes the list of everyone aboard, with what each is doing and what stopped them. |  |
| Previous Row | Chooses the row above, in the crew list or in an open window of orders. |  |
| Next Row | Chooses the row below, in the crew list or in an open window of orders. |  |
| Top View | Looks straight down on you from above, with the way you face at the top. |  |
| Camera Closer | In first or third person, moves the camera half a foot closer. |  |
| Camera Farther | In first or third person, moves the camera half a foot farther back. |  |
| Lower Camera Angle | In first or third person, brings the camera down by one degree. |  |
| Raise Camera Angle | In first or third person, raises the camera by one degree, once it stands back from your eyes. |  |
| Dimmer Head-Up Display | Makes the head-up display at the helm fainter. |  |
| Brighter Head-Up Display | Makes the head-up display at the helm stronger. |  |
| Crew Chat | Hides the chat of the crew, or shows it again. |  |
| Show/Hide Display | Hides everything drawn over the view: the crosshair, the lines of text and the head-up display. |  |
| Spacecraft Orders | Opens or closes the Spacecraft window, where you give the ship its mission. |  |
| Unit Orders | Opens or closes the Unit Orders window, where you give orders to the people aboard. |  |
| Previous Button | In a window of orders, chooses the button to the left. |  |
| Next Button | In a window of orders, chooses the button to the right. |  |
| Fight | Opens or closes the fight panel, where you load a target, choose rounds and read what your shots did. |  |
| Tune | Opens the Systems tab's sliders over the running ship and frees the cursor for them. |  |
| Fire Turret | At a turret, fires it for as long as you hold the key. |  |
| Nose Up | Raises the nose while held. |  |
| Nose Down | Lowers the nose while held. |  |
| Turn Left | Turns the ship to the left while held. |  |
| Turn Right | Turns the ship to the right while held. |  |
| Roll Left | Rolls the ship to the left while held. |  |
| Roll Right | Rolls the ship to the right while held. |  |
| Thrust Forward | Pushes the ship forward while held. | No key in the Classic set |
| Thrust Backward | Pushes the ship backward while held. | No key in the Classic set |
| Thrust Left | Pushes the ship to the left while held. |  |
| Thrust Right | Pushes the ship to the right while held. |  |
| Thrust Up | Pushes the ship up while held. |  |
| Thrust Down | Pushes the ship down while held. |  |
| Brake | Brakes the ship while held. |  |
| Brake Drift | Stops the ship drifting sideways and up or down while held, and leaves its speed ahead. |  |
| All Stop | Sets every throttle to zero. |  |
| Increase Throttle | Raises the throttle by one step. |  |
| Decrease Throttle | Lowers the throttle by one step. |  |
| Full Throttle Forward | Sets the throttle to full ahead. |  |
| Full Throttle Reverse | Sets the throttle to full reverse. |  |
| Moorings | Secures or casts off the moorings. |  |
| Headlight | Turns the headlight on or off. |  |
| Navigation Lights | Turns the navigation lights on or off. |  |
| Rotating Beacons | Turns the rotating beacons on or off. |  |
| Strobes | Turns the strobes on or off. |  |
| Helm Landing Gear | Extends or retracts the landing gear from the helm. |  |
| Gravity Drive | Turns the gravity drive on or off. |  |
| Gravity Drive Hold | Changes the gravity drive between full power and holding. |  |
| Power Plant | Turns the power plant on or off. |  |
| Change Reference | Changes what the helm instruments read against: the planet, the system or the sector. |  |
| Close Hull Doors | Closes every hull door. |  |
| Hull Door Switch | Works the hull door from the helm, as a remote switch. |  |
| Engage FTL Drive | Engages or disengages the FTL drive. | No key in the Classic set |
| Select FTL Drive | Chooses which FTL drive the helm works. | No key in the Classic set |
| Look Around | While held, the mouse looks around and leaves the ship alone. | No key in the Classic set |
| Leave Helm | Gets up from the helm. | No key in the Classic set |
| Command Seat: Headlight | Turns the headlight on or off. |  |
| Command Seat: Close Hull Doors | Closes every hull door. |  |
| Command Seat: Hull Door Switch | Works the hull door from the command seat, as a remote switch. |  |
| Remote Camera | Looks through a camera of the ship, or through your own eyes again. |  |
| Next Camera | Looks through the next camera. |  |
| Previous Camera | Looks through the camera before. |  |
| Command Seat: Command | Makes the command seat a command seat again. |  |
| Command Seat: Engineer | Makes the command seat an engineer station. |  |
| Command Seat: Fire Control | Makes the command seat a fire control station. |  |
| Command Seat: Helm | Makes the command seat the helm. |  |
| Command Seat: Navigator | Makes the command seat a navigator station. |  |
| Command Seat: Sensors | Makes the command seat a sensor station. |  |
| Command Seat: Shields | Makes the command seat a shield station. |  |
| Scope: Tilt Up | Turns the view of the scope up while held. |  |
| Scope: Tilt Down | Turns the view of the scope down while held. |  |
| Scope: Turn Left | Turns the view of the scope left while held. |  |
| Scope: Turn Right | Turns the view of the scope right while held. |  |
| Scope: Top View | Shows the scope from above. |  |
| Scope: Target View | Turns the view of the scope toward the target. |  |
| Scope: Zoom In | Zooms the scope in while held. |  |
| Scope: Zoom Out | Zooms the scope out while held. |  |
| Scope: Normal Zoom | Puts the zoom of the scope back to normal. |  |
| Sensors | Turns the sensors on or off. |  |
| Lock On | Locks on to the selected target. |  |
| Release Lock | Releases the lock on the target. |  |
| Scan | Scans with the sensors. |  |
| Next Weapon Bay | Shows the next weapon bay. |  |
| Previous Weapon Bay | Shows the weapon bay before. |  |
| Minimum Bay Power | Sets the power of the bay to its lowest. |  |
| Maximum Bay Power | Sets the power of the bay to its highest. |  |
| Decrease Bay Power | Lowers the power of the bay while held. |  |
| Increase Bay Power | Raises the power of the bay while held. |  |
| Fire | Fires the weapon bay at the target chosen on its scope. |  |
| Transporter | Turns the transporter on or off. |  |
| Transporter: World Mode | Shows the world below on the transporter. |  |
| Transporter: Room Mode | Shows the rooms you can transport to. |  |
| Transporter: Sensor Mode | Shows what the sensors see on the transporter. |  |
| Fewer Transporter Pads | Uses one transporter pad fewer. |  |
| More Transporter Pads | Uses one transporter pad more. |  |
| Transport From | Sets where to transport from. |  |
| Transport To | Sets where to transport to. |  |
| Transporter: Center Map | Centers the map of the transporter. |  |
| Engineer: FTL Drive | Turns the FTL drive on or off. |  |
| Engineer: FTL Drive Setting | Changes the setting of the FTL drive. |  |
| Engineer: Engage FTL Drive | Engages or disengages the FTL drive. |  |
| Engineer: Select FTL Drive | Chooses which FTL drive you work. |  |
| Engineer: Gravity Drive | Turns the gravity drive on or off. |  |
| Engineer: Gravity Drive Hold | Changes the gravity drive between full power and holding. |  |
| Turn Rate Tuning Up | Adjusts the turn rate tuning of the drive while held. |  |
| Turn Rate Tuning Down | Adjusts the turn rate tuning of the drive while held. |  |
| Turn Rate Tuning Left | Adjusts the turn rate tuning of the drive while held. |  |
| Turn Rate Tuning Right | Adjusts the turn rate tuning of the drive while held. |  |
| Hold Turn Rate Tuning | Holds the turn rate tuning. |  |
| Acceleration Tuning Left | Adjusts the acceleration tuning of the drive while held. |  |
| Acceleration Tuning Right | Adjusts the acceleration tuning of the drive while held. |  |
| Hold Acceleration Tuning | Holds the acceleration tuning. |  |
| Engineer: Power Plant | Turns the power plant on or off. |  |
| Power Plant Tuning Up | Adjusts the tuning of the power plant while held. |  |
| Power Plant Tuning Down | Adjusts the tuning of the power plant while held. |  |
| Hold Power Plant Tuning | Holds the tuning of the power plant. |  |
| Shields | Turns the shields on or off. |  |
| Balance Shields | Balances the power of the six shields. |  |
| Power Source 1 | Selects power source 1 of those shown on the power relay. |  |
| Power Source 2 | Selects power source 2 of those shown on the power relay. |  |
| Power Source 3 | Selects power source 3 of those shown on the power relay. |  |
| Power Source 4 | Selects power source 4 of those shown on the power relay. |  |
| Power Source 5 | Selects power source 5 of those shown on the power relay. |  |
| Power Source 6 | Selects power source 6 of those shown on the power relay. |  |
| Power Source 7 | Selects power source 7 of those shown on the power relay. |  |
| Power Source 8 | Selects power source 8 of those shown on the power relay. |  |
| Power Consumer 1 | Selects power consumer 1 of those shown on the power relay. |  |
| Power Consumer 2 | Selects power consumer 2 of those shown on the power relay. |  |
| Power Consumer 3 | Selects power consumer 3 of those shown on the power relay. |  |
| Power Consumer 4 | Selects power consumer 4 of those shown on the power relay. |  |
| Power Consumer 5 | Selects power consumer 5 of those shown on the power relay. |  |
| Power Consumer 6 | Selects power consumer 6 of those shown on the power relay. |  |
| Power Consumer 7 | Selects power consumer 7 of those shown on the power relay. |  |
| Power Consumer 8 | Selects power consumer 8 of those shown on the power relay. |  |
| Give Antidote | Treats the patient with antidote. |  |
| Give Antitoxin | Treats the patient with antitoxin. |  |
| Decontaminate | Decontaminates the patient. |  |
| Defibrillate | Uses the defibrillator on the patient. |  |
| Bandage | Bandages the patient. |  |
| Operate | Operates on the patient. |  |
| Physical Therapy | Gives the patient physical therapy. |  |
| Previous Condition | Shows the condition of the patient before. |  |
| Next Condition | Shows the next condition of the patient. |  |
| Chart: Neighbor Sectors | Shows or hides the sectors next to yours. |  |
| Chart: System Names | Changes which systems have their names on the chart of the sector. |  |
| Chart: Orbit Rings | Shows the orbits of the planets, then those of the moons too, then none. |  |
| Chart: Wormholes | Shows or hides wormholes on the chart. |  |
| Chart: Move Left | Moves the view of the chart left while held. |  |
| Chart: Move Right | Moves the view of the chart right while held. |  |
| Chart: Move Up | Moves the view of the chart up while held. |  |
| Chart: Move Down | Moves the view of the chart down while held. |  |
| Chart: Center on Star | Puts the star in the middle of the chart. |  |
| Chart: Follow Ship | Puts your ship in the middle of the chart and keeps it there. |  |
| Chart: Zoom In | Zooms the chart in while held. |  |
| Chart: Zoom Out | Zooms the chart out while held. |  |

### UV editor

| Action | What it does | Where |
|---|---|---|
| UV Editor | Opens or closes the UV editor beside the view, on any tab. | UVs in the Surface header |
| Unwrap | Opens the Unwrap menu for the selected faces or parts, in the UV editor and in the view. | Unwrap in the UV editor |
| Pin | Pins the selected corners, so no unwrap moves them. | Pin in the UV editor |
| Unpin | Unpins the selected corners. | Unpin in the UV editor |
| Pack Islands | Packs the selected faces' islands into their texture as tightly as they fit, pinned islands left where they are. | Pack Islands in the UV editor |
| Stitch | Moves the island across each selected edge so its corners meet the selected ones, keeping the look. | Weld › Stitch in the UV editor |
| Weld | Opens the Weld menu: put the selected corners at each spot on their middle, or stitch. | Weld in the UV editor |
| Align | Lines the selected corners up across the way they spread least. | Align in the UV editor |
| Snap | Opens the Snap menu: put the selected corners on the nearest texel corner. | Snap in the UV editor |
| Select Island | Selects the whole island under the pointer; with Shift it adds it. | Double click in the UV editor |
| Select Corners | Clicks select corners. | Corners in the UV editor |
| Select Edges | Clicks select edges: their two corners. | Edges in the UV editor |
| Select Islands | Clicks select whole islands. | Islands in the UV editor |
| Flip | Mirrors the selected corners across U or V, over the same image. | Align › Flip in the UV editor |
| Rotate 90° | Turns the selected corners a quarter turn, over the same image. | Align › Rotate 90° in the UV editor |
| Pan UV Editor | Holding it, a left drag slides the texture. |  |
| Save UV Layout as Image | Saves the selected texture's islands as a PNG at the texture's own size, clear behind the lines, to paint over in another program. | Layout › Save UV Layout as Image in the UV editor |

### Surface

| Action | What it does | Where |
|---|---|---|
| Mark Tool | Puts lettering, a picture or a name from the game on the hull. | Mark on the Surface tool shelf |
| Panel Lines Tool | Draws panel lines on the hull through the points you click, or copies an area of the hull to a decal. | Panel Lines on the Surface tool shelf |
| Panel Lines from Edges | Draws panel lines along the edges selected in edit mode. | Lines from selected edges, in the Panel Lines tool |
| Make Lens | Makes the selected parts into Light, Nav, Beacon or Strobe lenses. | Lens on the Surface tool shelf |
| Select by Surface | Opens a menu of the textures, slots, paint, effects and looks on the ship, and selects every face with the one you choose. | Select in the header of the Surface tab |

### Interior

| Action | What it does | Where |
|---|---|---|
| New Room | Click where a new room goes: a box, a round or a domed room, or a ball. | Room on the shelf, Interior › Layout |
| Room by Corners | Click a room's corners on the floor, and drag a side to bend it. | Room, By Corners on the shelf, Interior › Layout |
| Room from Model or Hull | From Model makes a room of a hull part's whole inside at one click, or of parts you modeled. | Room, From Model or Hull Interior on the shelf, Interior › Layout |
| Mark Entrance | Click the hull where people come in. | Entrance on the shelf, Interior › Layout |
| Door | Click a wall to put a door in it. | Opening, Door on the shelf, Interior › Layout |
| Opening | Click a wall to cut an open doorway through it. | Opening on the shelf, Interior › Layout |
| Window | Click a wall to put a window in it. | Opening, Window on the shelf, Interior › Layout |
| Platform Box | Drag inside a room to draw a floor with its own gravity. | Platform, Box on the shelf, Interior › Layout |
| Platform by Corners | Click a platform's corners inside a room. | Platform, By Corners on the shelf, Interior › Layout |
| Whole Floor Platform | Click a height in a room to put a platform there that reaches the walls all around. | Platform, Whole Floor on the shelf, Interior › Layout |
| Next Behind | Goes on to the next part or room behind the one under the pointer. | While a room, hallway or platform is being placed |
| Hallway | Click two doorways to join them, or click the corners of the way the hallway takes. | Hallway on the shelf, Interior › Layout |
| Ladder Ramp | Click a floor, then another at a different height, to join them on foot. | Stairs and Lifts on the shelf, Interior › Layout |
| Lift | Click the floor of each room where the lift stops. | Stairs and Lifts, Lift on the shelf, Interior › Layout |
| Join Rooms | Joins the two selected rooms by a door, an opening or a hallway. | Interior › Join Rooms |
| Merge Rooms | Makes the selected rooms one room. | Interior › Merge Rooms |
| Split Room | Click a line across the selected room to make two rooms of it. | Interior › Split Room |
| Test Ship Fit | Shows whether a ship or a vehicle fits the selected room, at rest and on its way in, and the place on the floor nearest the opening where it does. | Interior › Test Ship Fit |
| Align View to Floor | Turns the view and the cut square to the selected room's own floor. | Interior › Align View to Floor |
| Bake Room Light | Writes the light of the glowing faces in the selected rooms into the walls and objects around them, as the card has it set. | Interior › Bake Room Light, or Light on the card of the room |
| Clear Baked Light | Takes the baked light off the selected rooms again. | Interior › Clear Baked Light, or Light on the card of the room |
| Delete Room | Deletes the selected rooms with the parts Drydock keeps for them. | Interior › Delete Room |
| Lay Crew Paths | Lays the paths the crew walk, through the whole ship. | Lay Crew Paths on the shelf, Interior › Crew |
| Test Route | Click two places to see the way the crew take between them, or where it breaks and why. | Test Route on the shelf, Interior › Crew |
| Snap Rooms | Turns snapping to rooms, their floors and the hull on or off in the Interior tab. | Snap in the row over the view, Interior tab |
| Save Room | Keeps the selected rooms in the project library, with what stands in them, to place again in any ship. | Interior › Save Room |
| Revert Room | Puts a placed copy of a saved room back as the library has it. | Interior › Revert Room |
| Keep Rotation | With it on, dragging and Put on move things without turning them. | The Arrange panel, or Interior › Keep Rotation |
| Put on Floor | Stands the selected things on the floor of their room. | Interior › Put on Floor |
| Put on Wall | Click a wall to set the selected things against it, upright. | Interior › Put on Wall |
| Hang from Ceiling | Puts the selected things up under the ceiling of their room. | Interior › Hang from Ceiling |
| Row of Copies | Copies the selected things in a straight row, across the room or along a wall. | Interior › Row of Copies |
| Ring of Copies | Copies the selected things around a point you click. | Interior › Ring of Copies |
| Mirror Objects | Flips the selected things to the other side of their room. | Interior › Mirror Objects |
| Align Objects | Lines the selected things up with the first one you selected, which stays where it is. | Interior › Align Objects |
| Space Evenly | Makes the gaps between the selected things equal, or sets every gap to a length. | Interior › Space Evenly |
| Open in Surface | Opens the Surface tab with the same things selected, for UVs and painting. | Interior › Open in Surface |

## Edits in the core

### bodies.ts

| Edit | What it does |
|---|---|
| `addBody(shape, opts)` | a new Hull or Mesh part from a net, which it keeps. shapeBody gives the net of a shape. |
| `setPoints(part, points, to)` | whether lines end at the points named, or run on through them. |
| `setLines(part, lines, to)` | straight, curved, soft, hard, handles and steps. |
| `setAreas(part, areas, to)` | flat, one way, smooth, or its diagonal turned. |
| `setBody(part, to)` | New Lines Are Straight, or with `fromFaces` a net made again from the part's faces as they are, for one that was changed elsewhere (formState). |
| `setCutter(part, step, shape)` | changes a body that a part was cut with and cuts again; null takes the cut out. |

### calls.ts

| Edit | What it does |
|---|---|
| `placeKit(library, placements, game)` | copies kit pieces (kitPieces) from the `library` design into this one, in one undoable step. |
| `placeProps(lib, placements, linked)` | places props from prop library `lib` ({ design, companion, path }, the path relative to this design's folder) in one undoable step. |
| `revertPropOverrides(target)` | Revert Overrides on placed prop `target.placed` (every overridden part set back to the library as this design last read it, moved by its placement, and the members deleted here placed again under the lowest free ids, which can be … |
| `updateProps(libs, only)` | brings the placed props of the library refs `libs` names (ref key to the library as read now, { design, companion, path }) up to their library, each prop propStatus calls 'outOfDate'; `only` limits it to those prop keys. |
| `pasteParts(clip, matrix, game, sheets)` | copies the parts of `clip` (clipOf) into this design, in one undoable step labeled "Paste" for one part and "Paste N parts" for more. |
| `importMesh(data, opts)` | imports a model file's bytes as one undoable step, making Hull parts (`opts.target` 'hull'), which block walking, or Mesh parts ('mesh'), which can be walked through as the game's own import makes them. |
| `splitLengthwise(faces, opts)` | divides flat four-sided faces into strips along the part's length (`strips` of them, 2 to 16, or 'auto', as few as it takes), so that panel lines run straight over a tapering nose or tail instead of zig-zagging across each face's … |
| `setCornerGlow(faces, glow, at)` | gives the faces' corners glow `glow`, [r, g, b] 0 to 255 (black clears it), or a fade of two: |
| `setEffectIntensity(faces, value, at)` | how strongly the surface effect shows at the faces' corners (1 is the game's default), stored as the game's 32-bit float, or a fade of two values as setCornerGlow's. |
| `tieToSystem(faces, system, opts)` | ties the faces to a ship system so they show its surface effect: |
| `pinUVs(target, on, layer, opts)` | pins (or unpins) corners ({ corners }) or whole islands ({ islands: ids }) on a layer, so no unwrap moves them; allStates does the same in every other state's same face. |
| `setQuality(q)` | CompanionEdit setQuality(q): sets the chosen quality, 1 to 255, kept in the companion; the design's Min Quality stays as it is. |
| `setNewPartType(t)` | CompanionEdit setNewPartType(t): remembers 'Hull' or 'Mesh' as the part type Shift+A adds a shape as. |
| `setGuideStep(step, done)` | CompanionEdit setGuideStep(step, done): ticks a step of the building guide for this ship, or takes the tick off. |
| `setIgnored(marks, on)` | CompanionEdit setIgnored(marks, on): ignores what these marks are about, or shows it again. |
| `setSystemMarkers(markers)` | CompanionEdit setSystemMarkers(markers): sets Preview-only coordinates for unplaced systems, or clears them with null. |
| `setModPacks(packs)` | CompanionEdit setModPacks(packs): sets lightweight mod/asset pack metadata references (no binary bytes), or clears them with null or []. |
| `putBackNotes(text)` | CompanionEdit putBackNotes(text): the companion of an earlier save, by its text, in the place of the one the design has: for a ship whose file lost it to a save outside Drydock. |
| `setStationSet(stationId, change)` | CompanionEdit setStationSet(stationId, change): replaces the station-set override of station or console `stationId` with the part ids to add and to take out (a list left out is empty); null removes the override. |
| `saveProbe(probe)` | CompanionEdit saveProbe(probe): keeps a probe by its name, in the place of a saved probe of the same name or at the end. |
| `deleteProbe(name)` | CompanionEdit deleteProbe(name): removes the saved probe named `name`. |
| `dropStaleEntries()` | CompanionEdit dropStaleEntries(): removes every entry the readers report as stale for the design, and nothing else: the `stale` entries of stationSets() (an override naming a part the design doesn't hold, or one that can't be … |
| `setReference(plane)` | CompanionEdit setReference(plane): adds the reference picture `plane`, or puts it in the place of the one with its id. |
| `setReferences(planes)` | CompanionEdit setReferences(planes): setReference for each plane in turn, as one undo step: a batch of pictures added together (Add from link) is taken back together. |
| `removeReference(id)` | CompanionEdit removeReference(id): takes the reference picture with id `id` out of the companion (the file is left alone). |
| `setLiveSymmetry(part, sym)` | CompanionEdit setLiveSymmetry(part, sym): keeps Hull or Mesh part `part`, or the room whose walls it shows, symmetric about `sym` while it is edited (see liveSymmetryEdits); null turns it off. |
| `unlinkPart(id)` | CompanionEdit unlinkPart(id): takes part `id`, or each of a list of parts, out of its group of linked copies (duplicateLinked), as Blender's Make Single User: it keeps its shape and is edited on its own from then on. |
| `setSketch(sketch)` | CompanionEdit setSketch(sketch): adds the sketch, or puts it in the place of the one with its id. |
| `setSketches(sketches)` | CompanionEdit setSketches(sketches): setSketch for each in turn, as one undo step: a drag that erases strokes of several sketches. |
| `removeSketch(id)` | CompanionEdit removeSketch(id): takes the sketch with id `id` out, its strokes with it. |
| `setPartName(id, name)` | CompanionEdit setPartName(id, name): gives part `id` a display name, kept in the companion (the game's group field is not touched). |
| `makeProp(name, ids)` | CompanionEdit makeProp(name, ids): in a prop library, a new prop named `name` (trimmed) of parts `ids`, a door's helpers brought along (the parts tied to it and the lining its record names), each member a stable id that is never … |
| `updateProp(key, name, ids, keep)` | CompanionEdit updateProp(key, name, ids, keep): redefines prop `key` as parts `ids` (a door's helpers brought along) plus `keep`, its members the caller couldn't select (hidden, locked, outside local view); kept members keep … |
| `dissolveProp(key)` | CompanionEdit dissolveProp(key): prop `key` goes and its parts stay; its key is never given again. |
| `makePropLocal(target)` | CompanionEdit makePropLocal(target): |
| `relocateLibrary(key, path, id)` | CompanionEdit relocateLibrary(key, path, id): |
| `hideFaces(part, faces)` | CompanionEdit hideFaces(part, faces): hides faces of Hull or Mesh part `part` in the app's edit mode, each given as its corners (meshTopology's points of the face). |
| `showFaces(part)` | CompanionEdit showFaces(part): shows every hidden face of part `part` again (hideFaces). |

### edits.ts

| Edit | What it does |
|---|---|
| `addPart(part)` | adds a whole part (one newPart made, say) under its own id, which must be free. |
| `deletePart(id)` | deletes part `id`. |
| `duplicatePart(id, matrix)` | copies part `id` under the lowest free id, moved by `matrix` when given. |
| `duplicateLinked(id, matrix)` | duplicatePart's copy of Hull or Mesh part `id`, moved by `matrix` when given, made a linked copy of the part in the same step, as Blender's Duplicate Linked (Alt+D): the two share one surface (shape, paint, palette slots and face … |
| `duplicatePlacedProps(placed, matrix)` | Duplicate Linked of the placed props `placed` (their keys): each prop's parts copied as they stand, moved by `matrix`, ties among them and a door's record kept, each a new placed prop of the same library prop with the same … |
| `transformParts(ids, matrix)` | moves, turns or scales the parts `ids` by `matrix` (see translation, rotation, scaling, multiply). |
| `moveTurretPiece(id, piece, matrix)` | moves, turns, scales or mirrors one piece of turret `id` by `matrix`, and nothing else of it: |
| `transformDesign(matrix)` | moves, turns or scales the whole design by `matrix`, doors, gear, lifts and turrets included. |
| `setPartSettings(id, values)` | changes settings of part `id`. |
| `setPartGroup(id, group)` | sets or clears the game group name on part `id` (empty text or null clears it). |
| `setPartState(id, state)` | puts a door, landing gear or lift in a state (a door: |
| `setPartFlags(ids, flags)` | hides, shows, locks or unlocks the parts `ids` with the game's own designer flags (BIT_HIDE, BIT_LOCK in each part's header bits): flags is { hidden?, locked? }, each true to set and false to clear. |
| `setPathEnds(id, ends)` | moves the two ends of a walk path, ladder path or fence `id`. |
| `setOperatorPlace(id, place)` | moves station `id`'s operator, or turret `id`'s gunner, to `at`, or turns them: |
| `setFaceAttributes(id, faces, patch, opts)` | sets face attributes (paint, texture slot, theme colour, shine, glow, opacity) of part `id`'s faces, listed by number or 'all'. |
| `replaceGeometry(id, faces, opts)` | gives part `id` new faces (from the shape builders, say). |
| `smoothParts(ids, opts)` | smooths the normals of parts `ids`, so round shapes read as round: corners shared by neighbouring faces whose facings differ by `opts.creaseDeg` (40 degrees by default) or less get one averaged normal, and sharper edges stay … |
| `flattenParts(ids, opts)` | flattens the normals of parts `ids`, as the game's Flatten does: each triangle's corners get that triangle's own normal, so every face shows its facets. |
| `projectPartUV(ids, mode, grid, opts)` | maps the texture onto every face of parts `ids` as the game designer's Project, Cylindrical and Spherical tools do, from the grid plane `grid` (a transform from grid coordinates to the design's; identity is the design's own … |
| `autoUV(faces, opts)` | lays out the faces' UVs so one texture repeat covers `tileFt` feet (a generator's tileFt, say). |
| `transformUV(faces, t)` | scales, turns (degrees, counter-clockwise) and moves the faces' UVs (or islands of them by id, or corners: target) about the middle of their UV bounds (or each island's own, or a UV: pivot), as the game moves each picked corner. |
| `atlasUV(faces, opts)` | lays the faces out as islands packed onto one 0-1 texture sheet (an atlas), every island at one texel density, `marginPx` (default 8) apart and half that from the sheet's edges. |
| `setEffectUV(faces, mode)` | lays out the faces' effect UVs, where the surface effect's frame lands. |
| `applyLook(faces, look)` | gives the faces a named look from LOOKS: |
| `setFinish(faces, patch)` | sets the faces' paint (a QColor; null clears it), colorTheme (0 to 5; null clears it), opacity, shine, reflectivity and selfIllumination, in one step however many parts they are in. |
| `setUVs(face, uvs)` | sets one face's UVs exactly, one [u, v] per triangle corner in `tris` order (3 per triangle). |
| `setDesignProperties(patch)` | changes what the game's Design Properties dialog shows ({ name?, description?, structure?, streamlining?, landingOrientation?, orbitOrientation?, props? }). |
| `setPaletteSlot(index, slot)` | sets palette slot `index` (0 to 14) to a texture library id or a custom image. |
| `addTexture(source, opts)` | adds a texture to the design's texture list (the companion's surface entry); it takes no slot until faces use it. |
| `renameTexture(id, name)` | renames texture `id` ('tex-3') of the texture list. |
| `setTextureKind(id, repeats)` | texture `id` repeats across faces (a Surface, true) or is laid once (a Picture, false). |
| `applyTexture(faces, texture, opts)` | puts a texture on the picked faces as one undo step: adds it to the list when new, places it (its slot or sheet rect, a free slot, else an automatic repack of the palette, all in the same step), sets the faces' slot and lays … |
| `packPalette(opts)` | packs every unpinned texture faces use again, as one undo step: a Surface in a slot of its own, a Picture a piece of a shared sheet, sharing colors only where the change can't be seen. planPack says what it would do. |
| `moveSlot(from, to)` | slot `from`'s content and faces go to slot `to`, `to`'s to `from` (every state's faces follow; pins too). |
| `mergeSlots(from, into, opts)` | slot `from`'s faces go to slot `into` and `from` is freed: the same picture as it is, two pictures on one sheet; a repeating image is refused unless opts.usePicture gives `from`'s faces `into`'s picture. |
| `clearSlots(offers)` | makes room on the palette by the offers named (roomOffers): slots unpinned, repeating textures and the game's own drawn out as pictures on shared sheets, pictures made smaller. |
| `freeSlot(slot, opts)` | a slot no face uses goes back to the game's default library texture for its number, and one that only default floors and ceilings show, which then show the walls' picture; with opts.into, its faces merge there first. |
| `pinSlot(slot, on)` | pins a slot (Pack and the automatic repack never move it) or unpins it. |
| `replaceTextureImage(target, png, opts)` | texture `target` (an id, or { slot }) shows `png`: on its own slot the image swaps and no UV moves; on a sheet its rect is redrawn, or that sheet alone packed again when it needs more room. |
| `startStack(texture, opts)` | texture `texture` is painted in layers from now on: its picture is the bottom image layer, with an empty paint layer above. |
| `addLayer(texture, layer)` | a new layer on a texture painted in layers (paint, a fill, a picture, a text or a display), on top or at place `at` from the bottom. |
| `setLayer(texture, layer, patch)` | changes a layer's name, whether it shows, its opacity (0 to 1), blend, mask, fill, or the fields given of its text or display. |
| `removeLayer(texture, layer)` | takes layer `layer` ('layer-2') off; the last one stays. |
| `moveLayer(texture, layer, to)` | puts a layer at place `to`, counted from the bottom (0). |
| `resizeStack(texture, size)` | every layer resampled once to a new size, 1 to 2048 px a side, in any shape. |
| `setLayerImage(texture, layer, png, opts)` | the pixels of a paint or image layer replaced by `png`, which must be the layers' size unless `opts.fit` says what becomes of another: |
| `commitTexture(texture, opts)` | a texture's layers drawn to its sheet as the game will show it: |
| `commitTextures()` | every sheet that is out of date with its layers drawn, as one step, those sharing a slot included. |
| `unwrap(faces, opts)` | lays the picked faces' UVs again, as one undo step: conformal by default (cut at the UVs' breaks and at seams marked by hand, stretch evened out, pinned corners kept), or the game's 'facing', 'face' or 'edges', or 'view'. |
| `markSeams(target, on)` | marks (on) or clears (off) seams for the next unwrap: the edges picked faces share, or { part, state?, edges }. |
| `seamsFromAngle(faces, deg)` | marks every edge two picked faces share that is sharper than `deg` (30 by default) as a seam. |
| `clearPendingSeams(faces)` | takes away the seams marked or cleared by hand on the picked faces, so the islands are the UVs' own again. |
| `packIslands(target, opts)` | lays a texture's islands again on its picture or sheet rect (MaxRects, pinned islands kept), density even, kept or set; the look kept on authored pixels. opts.sheetPx gives its picture a new size: one number is the longer side, … |
| `stitchUVs(target, opts)` | joins islands across edges of two faces, the partner moved rigidly so its corners meet; the look kept. |
| `weldUVs(target, opts)` | puts the picked corners at each 3D spot on their mean UV; the look kept. |
| `flipUVs(target, axis, opts)` | mirrors the picked corners' u or v about the middle of their UV bounds, over a fixed image. |
| `alignUVs(target, axis, opts)` | sets the picked corners' u or v (auto: the way they spread least) to their mean, over a fixed image. |
| `snapUVsToTexel(target, opts)` | puts each picked corner on the nearest texel corner of the image its face shows. |
| `projectUV(faces, projection, opts)` | the game's plane, cylinder or sphere projection (or box) placed by a gizmo; a picture's faces fitted inside it; pinned islands stay; the UVs move over the image unless keepLook. |
| `stripUV(faces, strip, opts)` | lays the faces along one strip of a repeating texture, U running on across their shared edges. |
| `setOverlay(part, mode)` | mark a part as an overlay ('follow': it moves with the hull under it in every edit that moves the hull, rigidly with a Parts-level move), as never to follow ('never'), or clear the mark ('auto': a Decal part, or a Mesh part lying … |
| `setDetail(faces, weight)` | the faces' Detail ('high', 'normal' or 'low'), a scale on their px per foot when unwrapped for painting or packed. |
| `setOwnTexels(faces, own)` | whether the faces keep texels of their own when unwrapped for painting. |
| `atlasTextures(target, opts)` | the faces' (or the textures named) looks on one new sheet, the slots it empties freed; overlays refused. |
| `makeDoor(ids, opts)` | makes the Mesh or Hull leaf parts `ids` into one door with all 11 motion states (0 Closed to 10 Open), stored Closed where the leaf was, with its doorway void and walk path tied to Open (and a hull void on an Outside side) and a … |
| `makeDoorFromPart(id, opts)` | turns part `id` (a Mesh, say) into a door whose Closed state is its faces, as the game's Make Door does. |
| `addDoor(faces, opts)` | adds a door whose Closed state is `faces` and whose Open state is empty. |
| `addLandingGear(faces, opts)` | adds landing gear whose Extended state is `faces`, stored Extended, with an empty Retracted state. |
| `addPartOfType(type, geom, settings, opts)` | adds a part of any type (by number or name, e.g. |
| `addScreenPlate(screen, opts)` | adds screenPlate(screen, opts) as a Mesh part in `group`. |
| `addRoom(spec, opts)` | adds a room, with inner faces only and its room void set in from them: a box { box: [min, max] }, or { footprint, floor, ceiling } with a polygon of [x, y] corners and the ceiling a height or a sloped plane { z, slopeX, slopeY }. … |
| `addBarrierBox(min, max, opts)` | adds an invisible Barrier part filling the box min..max, in `opts.group` when given. |
| `generateRoomVoid(roomId)` | rebuilds room `roomId`'s room void from its walls, floor and ceiling. |
| `editRoom(roomId, spec)` | reshapes room `roomId` to `spec` (as addRoom takes it) and regenerates its room voids in the same undo step. |
| `deleteRoom(roomId)` | deletes room `roomId` and its own room voids in one undo step. |
| `addLift(spec, opts)` | adds a lift: its Car and RoomVoid state meshes (LIFT_STATES) are `spec.car` and `spec.roomVoid`, given in the lift's own frame (where they stand at offset (0, 0, 0)), and each of `spec.stops` is a stop, { name, offset } or { … |
| `setLiftStops(liftId, stops)` | replaces lift `liftId`'s stops with `stops`, as addLift takes them; they read back in name order. |
| `addDoorBetween(roomA, roomB, at, opts)` | adds a working door between rooms `roomA` and `roomB` (or, with { hull: true }, between room A and the Hull part `roomB`) at a point on their shared wall: the opening, the door, its switches, its doorway void and a walk path … |
| `addBoardingRamp(hatch, spec)` | makes hull door `hatch`'s open stair a ramp the game boards: its floor (a barrier), its room void, the mouth (the door's Open-state hull void, ending where the ramp's floor meets the ground and grown past the collision padding) … |
| `addRampPath(hatch, spec)` | lays the crew path down hull door `hatch`'s ramp (the door's own walk path to the top of the stair, then legs over the treads and the ground, tied to its Open state). |
| `addWindow(where, at, opts)` | a window you can see through. |
| `addWindscreen(where, at, opts)` | the window a seat needs. |
| `generateWalkPaths(opts)` | builds a joined walk-path network through the rooms and doors to every station, berth and post. |
| `repair(repairId, problem)` | fixes a problem checkDesign found with its repair (the problem's `repair`, one of REPAIRS). |
| `scaleShip(s)` | scales the whole ship by `s` about the origin, its allocations and reference pictures with it, in one step. |
| `setVolumes(set, opts)` | sets the volumes in `set` ({ key, m3 } each, in order) as the game's Spacecraft Design Properties dialog takes each slider: over the hull volume the others give way, the framework first; under it the framework takes the spare. |
| `fitVolumes()` | fits the volumes to the hull volume by the game's rule with no slider held (the framework gives way first, or takes the spare). |
| `setModule(slot, cid)` | swaps the module in one of the six design-level slots (DESIGN_MODULE_SLOTS) for module `cid`, one of that slot's (modulesFor(slot)). |
| `setStationPads(part, pads)` | the pads of transporter station or console `part`. |
| `setPartModule(id, cid)` | swaps the module of station, console or turret `id` for module `cid`, one of the part's system (partModule(design, id).fits). |
| `addSectionLoft(spec, opts)` | lofts a hull section as sectionLoft(spec) does and adds it as a new part, a Hull ('Hull', the default: it blocks walking and holds the ship's volume) or a Mesh (type 'Mesh'), in group `group`; or, with `replace`, gives that … |
| `slicePart(id, plane, opts)` | slices face-list or state-mesh part `id` with `plane`, as sliceFaces does: |
| `cutPart(id, cutter, opts)` | cuts face-list or state-mesh part `id` with `cutter` (see CutterSpec) in one undo step. mode 'pocket' takes the cutter's solid out where it leaves one seam on the part (refused, naming hole, where it breaks through); 'hole' where … |
| `addPlates(host, plates, opts)` | adds raised plates on face-list or state-mesh part `host`, each a closed shell of its own as plateFaces builds it, all in one new Hull part (in `group`) or after the faces of face-list or state-mesh part `into`. |
| `loopCut(id, edge, opts)` | cuts loops round face-list or state-mesh part `id`'s ring of four-sided faces through `edge`, as loopCutFaces does: |
| `pushPull(id, region, opts)` | moves the faces of face-list or state-mesh part `id` that `region` picks ({ faces }, { seed, maxAngleDeg? }, { box } or { like, by }), as pushPullFaces does, and grows walls from the region's edge to its moved copy: |
| `inset(id, region, opts)` | insets the faces of face-list or state-mesh part `id` that `region` picks ({ faces }, { seed, maxAngleDeg? }, { box } or { like, by }), as insetFaces does: a border `width` feet wide grown inward from the region's edge ('region', … |
| `subdivideParts(ids, opts)` | subdivides face-list or state-mesh parts `ids`, as subdivideFaces does, in one undo step. |
| `bevelEdges(id, edges, opts)` | bevels the edges of face-list or state-mesh part `id` that `edges` picks ({ edges: [...] } by name, or { sharperThanDeg, within? } by angle), as bevelFaces does, in one undo step. |
| `filletParts(a, b, opts)` | fillets the join of face-list or state-mesh parts `a` and `b` with a rolling ball of `radius` feet, as filletFaces does, in one undo step: part `a` takes the result and part `b` is deleted. |
| `bridge(id, endA, endB, opts)` | joins two ends with a tube, as bridgeFaces does, in one undo step. |
| `deformPart(id, deform, range)` | tapers, twists or bends face-list or state-mesh part `id` over `range`, as deformFaces does, in one undo step. |
| `decimateParts(ids, opts)` | fewer triangles for nearly the same shape on face-list or state-mesh parts `ids`, in one undo step, as decimateFaces does each. |
| `shellPart(id, opts)` | gives face-list or state-mesh part `id`, an open surface, an even thickness, in one undo step, as shellFaces does. |
| `moveElements(id, elements, matrix, opts)` | moves the points `elements` names (MeshElements: points, edges or faces) in face-list or state-mesh part `id` by `matrix` (affine, as transformParts takes it; build it about the pivot, and a scale of 0 along an axis flattens). |
| `mergePoints(id, elements, opts)` | merges the points `elements` names (MeshElements) in face-list or state-mesh part `id` into one, as Blender's Merge: at 'centre', all at their mean; at 'first' or 'last', all at the first or last point given (elements must be { … |
| `mergeByDistance(id, opts)` | merges the points of face-list or state-mesh part `id` (or those `elements` names) that lie closer than distanceFt (more than FUZZ, at most 1 ft) to a lower-numbered point into it, which keeps its place (Blender's Merge by … |
| `dissolve(id, elements, opts)` | dissolves the points, edges or faces `elements` names (MeshElements; what is dissolved follows its form) in face-list or state-mesh part `id`, as Blender's Dissolve Vertices, Dissolve Edges and Dissolve Faces. |
| `deleteElements(id, elements, opts)` | deletes the points, edges or faces `elements` names (MeshElements) of face-list or state-mesh part `id`, as Blender's Delete Vertices, Edges and Faces. |
| `extrudeEdges(id, elements, opts)` | extrudes edges of face-list or state-mesh part `id`, as Blender's Extrude Edges, in one undo step "Extrude". |
| `joinFaces(id, faces, opts)` | makes the faces `faces` names (a FaceSelector) in face-list or state-mesh part `id` one face, which every pick and tool then takes whole. |
| `joinFlatFaces(ids, opts)` | joinFaces for every flat area of one look on face-list or state-mesh parts `ids`, in one undo step. |
| `slideElements(id, elements, opts)` | slides points along an edge, or edges along the faces beside them, on face-list or state-mesh part `id`, as Blender's Slide Vertices and Edge Slide. |
| `knifeCut(id, cut)` | cuts lines into the faces of face-list or state-mesh part `id`, as Blender's Knife without Cut Through. |
| `conformToSurface(part, target, opts)` | conforms part `part` (or its selected `opts.faces`) onto `target`'s surface, with optional standoff `offset`, `thickness`, projection `direction`, and `maxDistance`. |
| `makeWindowFromPart(part, opts)` | converts Hull or Mesh part `part` into a 3D Window part, optionally tied to `opts.room`, with `opts.opacity`, `opts.cutHull`, and `opts.keepSource`. |
| `setCanopyWindow(part, opts)` | updates an existing 3D Window / canopy part's hull-cutting toggle (`opts.cutHull`), glass opacity (`opts.opacity`), and/or room group (`opts.room`, or `null` to clear the group). |
| `wrapHull(rooms, opts)` | wraps all (or selected) rooms in a new closed, editable `Drawing::Form` Hull part with outward wall clearance (`opts.paddingFt`), cross-section count (`opts.sections`), flat color (`opts.flatColor`), and optional part display … |
| `setPrimitive(part, primitive)` | rebuilds a parametric Added primitive's net in place while preserving its frame and steps. |
| `convertToForm(part, opts)` | converts a parametric primitive or single-loop Mesh/Body into an editable sectioned FormDrawing. |
| `joinParts(into, ids)` | joins the face-list or state-mesh parts `ids` into part `into` (it may be listed too), as Blender's Join into the active object, in one undo step "Join". |
| `separateParts(id, how)` | separates faces of face-list or state-mesh part `id` into new parts, as Blender's Separate, in one undo step "Separate". |
| `symmetrizePart(id, sym)` | makes face-list or state-mesh part `id` symmetric about the plane `axis` = `at` (x = 0 by default), in one undo step. |
| `arrayPart(id, spec, opts)` | copies part `id` along a line or round an axis (see ArraySpec), in one undo step. |
| `withSymmetry(links, edits)` | runs the list of edits as one undo step, then rebuilds each linked part so its mirrored half follows the half the edits changed: without a twin, the part is made whole from its `keep` side as symmetrizePart does (+x kept by … |
| `withLinked(groups, edits)` | runs the list of edits as one undo step, then gives every other member of each group the shape a member was given: the first member, in the group's order, whose faces the edits changed (and that they didn't move whole) is the … |
| `shadeFaces(id, elements, opts)` | shades the faces `elements` picks (a FaceSelector) of face-list or state-mesh part `id` 'smooth' or 'flat', as Blender's Shade Smooth and Shade Flat. |
| `markEdges(id, elements, opts)` | makes edges of face-list or state-mesh part `id` 'sharp' or 'smooth', as Blender's Mark Sharp and Clear Sharp: the edges named, those between two points named, or all edges of the faces named. |
| `changePartType(part, targetType, opts)` | changes `part` to `targetType` in place (or adds a front quad when `opts.quadMode === 'addFront'`). |
| `extractFaceToPart(part, faces, targetType, opts)` | extracts `faces` from `part` into a new part of `targetType` (or converts in place when extracting all faces). |

### forms.ts

| Edit | What it does |
|---|---|
| `addForm(shape, opts)` | a new Hull or Mesh part from drawn sections, which it keeps. addSectionLoft along an axis makes such a form too. |
| `setForm(part, shape, opts)` | changes the sections a form was drawn with and makes it again in place. |
| `redraw(part)` | makes a form from its sections again, or a body from its points, lines and areas. |
| `setStandsOn(part, on)` | what a part goes along with: a form's id, 'none' for nothing, or null for the form it touches, as for every part at first. |
| `setBothSides(part, on)` | puts a Hull or Mesh part of any make on both sides of the ship, as a linked copy that is its mirror image across the middle and follows every change and every move; false takes the other one away. |

### gear.ts

| Edit | What it does |
|---|---|
| `makeGear(ids, spec)` | Mesh and Hull parts `ids` into one landing gear, a piece each in this order, with the panel lines and decals that belong to them. |
| `setGearMotion(id, spec)` | how landing gear `id` folds. |
| `takeOutGear(id, what)` | the landed pieces ('pieces') or one state ({ step }, 10 being flying) as Mesh parts to model on. |
| `putBackGear(id, opts)` | what was taken out of gear `id` goes back in, as it is now. |
| `setGearStep(id, state, how)` | state 1 to 10 of gear `id` is Drydock's to make again ('made'), or stored without faces ('empty'), so that the game shows the one before it. |
| `mirrorGear(id, plane)` | the same gear on the other side, a part of its own. |

### groups.ts

| Edit | What it does |
|---|---|
| `groupParts(ids, name)` | these parts as one group, kept in the companion (`groups`). |
| `groupRooms(rooms, name)` | these rooms as one group. |
| `setGroup(group, patch)` | renames group `group` (its key, 'group-1'), puts parts and rooms in it and takes them out. |
| `ungroup(group)` | the group is no more; its parts and the groups inside it stay, in the group it stood in, if any. |

### hands.ts

| Edit | What it does |
|---|---|
| `pullRoom(grab, to)` | pulls a thing of a room, as roomGrab gave it, and makes what that means: a bay, a hallway joined to the room by an opening, a ledge, a wall moved, a slope, a bend and the rest (pullMeans tells which before). |
| `roomToBody(room)` | from now on what one sees of a room is kept as points, lines and areas, which the hull's tools work on, and where people can be is fitted to it. |
| `duplicateRooms(rooms, matrix, opts)` | copies of rooms with what is in them and the joints between them, moved by `matrix` in the ship. |
| `arrayRooms(rooms, spec)` | linked copies of rooms in a row, a row along a wall, or a ring, as arrayContents takes it. |
| `unlinkRooms(rooms)` | each of these rooms is its own from now on. |

### interior.ts

| Edit | What it does |
|---|---|
| `makeRoom(shape, opts)` | adds a room Drydock keeps track of, in one step: its record, its plain surfaces and its hidden parts. |
| `reshapeRoom(room, shape, opts)` | gives a room another shape. |
| `setRoom(room, patch)` | changes a room's name, surfaces, light, gravity, crew use, access, sight, note or which parts belong to it, how high a platform's gravity goes, whether a room from a hull part has inner walls, or how far people stay from the hull … |
| `removeRoom(room, opts)` | deletes a room with the parts Drydock keeps for it, with `contents` what stands in it, and with `parts` its own parts whoever made them. |
| `letDrydockKeep(owner, job, key)` | hands a part or surface changed or deleted by hand back to Drydock, which makes it again. |
| `setRoomEdge(room, edge, open)` | leaves an edge of a room open on purpose, or has Drydock hold people there again. |
| `fitRoomToWalked(room)` | the other way out of room-outgrown ("Make the room fit it"). |
| `setPlayers(players)` | the eye heights the ship is made for, `eyeFt` and of the largest `largestEyeFt`, 0.5 to 7.5 ft, and how high the middle of the largest is over the floor, `largestMiddleFt`, from a character file; {}: the game's default human. |
| `refitWalked(room)` | makes a room's walked space again from its record, in place of one changed by hand. |
| `regenerateInnerWalls(room, opts)` | copies a room's inner wall mesh from its linked or enclosing closed Hull part. |
| `detachRoomPart(room, part)` | marks a managed child part as Custom while keeping its room lighting group. |
| `setPartRoom(ids, room)` | reassigns eligible parts to a room (or null for exterior), updating lighting group and belongs. |
| `syncRoomGroups(room)` | aligns every part in a room to one game group (preserving #osd/#osm mod tags), reclaiming the room's name when free. |
| `moveRooms(rooms, matrix)` | moves or turns rooms as one, in the ship, with everything in them and the links between them. |
| `resizeRoom(room, side, byFt, opts)` | moves one side of a room outward (inward under 0) with what stands by it. |
| `moveWalls(moves, opts)` | moves sides of several rooms in one go, each outward by its own `byFt`. |
| `scaleRoom(room, by, opts)` | scales a modeled room and its walked space by [x, y, z]. |
| `splitRoom(room, cut)` | splits a room in two along a line across its plan, its points in the room's own frame. |
| `mergeRooms(rooms, name)` | makes several rooms one, in the first one's frame. |
| `pairRooms(a, b)` | makes two rooms twins across the ship's middle, each the other's mirror image. |
| `unpairRooms(room)` | the room and its twin stay as they are and no longer follow each other. |
| `keepInside(inner, outer)` | cuts one room out of another and keeps the cut as either moves. |
| `adoptRoom(parts, opts)` | has Drydock keep track of a room found in the ship; `parts` are its row's in roomList. |
| `layBarrierFloor(lower, upper)` | lays a barrier in the slab between two stacked rooms, for one so thin that the game sees through it. |
| `addCorridor(spec)` | adds a corridor, drawn leg by leg ({ run, frame? }) or between two rooms ({ join, rooms }) with an opening of a door's size at each end. |
| `editCorridor(room, run, opts)` | gives a corridor another path. |
| `findAnotherWay(link)` | lays the corridor of a gap again, by the way findWay gives. |
| `addRoomLink(spec)` | joins two rooms, or a room and the outside, by a door, an opening or a window of any outline at any angle. |
| `setRoomLink(link, patch)` | moves or changes a door, opening or window. |
| `removeRoomLink(link)` | deletes a link of any kind, with the parts Drydock keeps for it, and closes the hole in the wall. |
| `closeGap(link)` | joins the two sides of a gap, now that they meet; refused with the reason when they don't. |
| `addLiftLink(spec)` | adds a lift between rooms: the car, and at each stop a door with what the game needs. |
| `setLiftLink(link, patch)` | changes a lift's stops (given whole) or size, or whether crew ride it. |
| `addSteps(spec)` | adds a ladder, stairs or a slope between two floors. |
| `markEntrance(room, at, size)` | marks where an entrance will be, with no parts; null for a room not drawn yet. |
| `unmarkEntrance(link)` | takes an entrance's mark away. |
| `addEntrance(spec, down)` | builds an entrance: a door in the hull with its hidden parts, and the way down to the ground the landing gear stands on. |
| `setFiringPoint(station, to)` | where a fire control station or console fires from: |
| `addUse(room, spec)` | adds what a room is for: a station, screen, seat, berth, post, parking spot, launcher or runway. |
| `attachUse(part, to)` | has a station, screen, seat or berth take its place from part `to` and move with it. |
| `berthHere(station)` | puts a berth on a station's operator place, so that its crew member starts where they work. |
| `setSolid(parts, how)` | how objects meet people: |
| `keepAboard(room)` | puts an unseen shell round a room people can leave the ship from (overboard), open where a door, hatch or ladder meets it. |
| `layCrewPaths(opts)` | lays the crew's paths through the rooms they use, in few and long legs. |
| `keepCrewPaths(on)` | whether Drydock lays the ship's crew paths again when its rooms change, kept with the ship. |
| `placeOn(ids, on, opts)` | puts things on a floor, a wall, a ceiling or another thing. |
| `arrayContents(ids, spec)` | copies a set in a row, along a wall if you like, or in a ring round a point. |
| `mirrorContents(ids, plane)` | flips a set across a plane, or across the middle of a room. |
| `alignContents(ids, axis, to, ref, frame)` | lines things up with the one that stays, part `ref`'s, or the first named. |
| `spaceContents(ids, axis, opts)` | makes the gaps between things equal. |
| `bakeRoomLight(on, opts)` | bakes the light of some rooms, or onto some faces, into the glow of their corners, in place of the last bake there. |
| `clearBakedLight(on)` | takes baked light off again. |
| `applyDimFixes(room, keys)` | makes the fixes of a Dim room that `keys` names (dimFixes), in one step. |
| `removeDimFix(room, key)` | takes a fix away; its parts, groups and faces are as they were. |
| `saveRoom(rooms, name, opts)` | makes a prop of one room or several with the joints between them, or takes in what stands in them now. |
| `placeRoom(lib, prop, at, opts)` | places a saved room. |
| `setPropFoot(prop, foot)` | where the prop stands on what is under it, a frame in the prop's own frame with +z up out of its base; null for the box round it. |

### sheets.ts

| Edit | What it does |
|---|---|
| `setTrimSheet(texture, o)` | the strips of a trim sheet, a new one with null. |
| `mapToStrip(faces, texture, strip, opts)` | faces laid along a strip, running on from part to part. |
| `snapToStrip(target, texture, strip)` | UV islands moved and scaled evenly to fill a strip. |
| `setTrimBands(texture, bands)` | the strips and pieces of a finished picture, all of them each time; null for a plain texture again. |
| `refitStrip(texture, strip, opts)` | the faces on a strip or piece whose edges were moved, laid on it as it is now. |
| `mapToBest(faces, texture, opts)` | each run of faces on the strip or piece that fits it best, as one step. bestStrips tells what it does. |
| `mirrorTwin(part, opts)` | a copy across a plane whose pictures read right; the part's own live symmetry plane when left out. |
| `addScreen(sheet, o)` | a display on a sheet, or on a new one with null. |
| `setScreenStyle(name, style)` | an own screen style, or null to remove it; its displays are drawn again. |
| `setDesignColors(set, opts)` | design colors set, or deleted with null. |
| `addMark(mark)` | lettering or a picture on flat hull, as a Decal part, with its twin when mirrored. |
| `setMark(part, patch)` | a mark's text, font, color or height, where it is now. |
| `placeDecal(texture, where, opts)` | a picture as a Decal part over faces, or at a point. |
| `copyToDecal(parts, outline)` | what the parts show inside an outline drawn on them, as a Decal part. |
| `makeLens(parts, kind, color, opts)` | parts made into lenses. |
| `addPanelLines(lines, opts)` | panel lines on the hull. |
| `editPanelLines(part, patch)` | a network's points, lines or look; its strips are built anew on the hull as it is. |

### turret.ts

| Edit | What it does |
|---|---|
| `makeTurret(base, opts)` | Mesh and Hull parts `base`, and `opts.gun`, into one turret, with the panel lines and decals that belong to them. |
| `setTurretPoints(id, points)` | where turret `id` turns and fires. |
| `setTurretGunner(id, gunner)` | the gunner's place, the way they face, their posture and their screen. |
| `takeOutTurretPiece(id, piece)` | the base or the gun of turret `id` as a Mesh part to model on. |
| `useAsTurretPiece(id, piece, ids)` | Mesh and Hull parts `ids` as the base or the gun of turret `id`. |
| `clearTurretFrames(id)` | drops the firing and reloading frames of turret `id`, which the game never shows on a ship. |

## Questions the core answers

### bodies.ts

| Question | What it answers |
|---|---|
| `shapeBody(kind, args)` | the net of a shape. |
| `bodyView(shape)` | what a net looks like, a cutter's too, before anything is cut from it. |
| `bodyAfter(shape, edit)` | a net after an edit of points, lines or areas, by the very code that the edit runs on the part. |
| `bodyLoop(shape, line, what)` | through the line with this id, the lines that run on into each other ('lines'), or the areas that a ring across its middle crosses ('areas'), by their ids. |
| `bodyReading(d, c, part, elements, step)` | what a pick is, for a part with a net and without one. |
| `bodyFaces(d, c, part)` | null for a part without a net. |
| `cutsOf(d, c, part)` | what was done to a body or a form and is done again after each change, in order, one that doesn't fit now among them. |
| `cutShape(c, part, step)` | the body that a part was cut with, in the ship; null for a step that keeps none. |

### calls.ts

| Question | What it answers |
|---|---|
| `loadDesign(bytes)` | Reads a .SoH file's bytes into a design. |
| `diffDesign(before, after)` | what changed from `before` to `after`, as a patch for patchDesign. |
| `sharedBufferViews(value, limit)` | where in `value` (a design, a patch, any message) a typed array is a view into a larger buffer, as paths with sizes; at most `limit` (10). |
| `patchDesign(before, patch)` | the design `patch` (from diffDesign(before, after)) turns `before` into. |
| `saveDesign(d, fileVersion)` | A design as .SoH file bytes (file version 2 by default, as the game writes; 1 for the older container). |
| `newDesign(kind, name)` | a new, empty 'spacecraft', as the game's designer starts one: no parts, the default texture palette and properties, at the versions the game writes. |
| `shapeFaces(shape, args)` | one shape's faces, by the same builders and checks as an edit's { shapes } (editFaces), so the app's Add menu builds what add_part_of_type's shapes build. |
| `applyEdit(d, e)` | The design after one edit, and what changed. |
| `applyEdits(d, edits)` | The design after several edits in turn, each made on the design the one before left, as one step, and what they changed together. |
| `kitPieces(library)` | the pieces of a kit library design: every group name its parts carry (an empty name is none, as in the game; names are told apart exactly, case and all), in the order each first appears, with its parts' ids and the box round … |
| `propsIn(lib)` | prop library `lib`'s props in key order, each { key, name, partIds, bounds, problem }: its member part ids, the box round its faces in its own frame (where a placement's matrix starts from), and why it can't be placed, or null. |
| `placedRooms(d, lib, prop, matrix, companion)` | the rooms prop `prop` takes where `matrix` would place it in `design`, the one answer Add › Prop, a linked paste and place_prop all give a placement: a door prop's two sides (the door builder's side detection from its record's … |
| `placingCost(d, companion, lib, props)` | what placing the props `props` (keys of `lib`) would do to the palette, changing nothing. placeProps does it in its own step: their pictures go onto shared sheets, but for those the design has already. |
| `doorPropRooms(d, lib, prop, matrix)` | a door prop's two rooms where `matrix` would place it in `design`, front first, as placedRooms finds them (each the group of the Room part whose room void the door builder's side detection finds on that side, the door's front its … |
| `clipOf(d, ids)` | a clip of the parts `ids` for pasteParts: the design with its header (so its palette) and only those parts, in file order (of a repeated id, the one the game holds). |
| `clipCenter(clip)` | the center of the box round a clip's faces (a state part's every state), feet; [0, 0, 0] when it has none. |
| `clipSheets(d, companion, ids)` | what a clip of the parts `ids` takes along besides itself, as text for pasteParts' `sheets`: the sheets painted in layers that they show, layers and all, and the marks and panel lines among them. null when there is nothing of the … |
| `turretPiecePivots(d, id)` | the point each piece of turret `id` turns and scales about by default: base its base pivot, gun its gun pivot, screen the center of the gunner screen's box (null when it has none), gunner the gunner's place. |
| `withPngText(png, keyword, text)` | `png` with one tEXt chunk added straight after IHDR; the image data is untouched. |
| `facesWhere(d, c, by)` | the faces of every part and state that match `by`, each criterion given holding: |
| `surfaceOf(d, c)` | the companion's texture list, or, with none, one derived from the .SoH: a texture a slot (source { slot }), named by its image name, library label or "Hull material", pins [0, 1]. |
| `whyNoLayers(d, c, texture)` | why texture `texture` can't start layers (startStack), as a sentence, or null when it can. |
| `committedDesign(d, c)` | the design with every sheet that is out of date with its layers committed, on a copy: what a save writes. |
| `committedSheets(d, c)` | committedDesign's design, with what a save should say: |
| `layerFiles(c)` | the files of the textures folder the layers and masks of every paint stack are kept in, those of a stack this version can't use included. |
| `uncommittedTextures(d, c)` | the ids of the textures whose sheet is out of date with their layers. |
| `gutterBox(c, texture)` | the box texture `texture`'s piece of a shared sheet is drawn in, its gutters included, as [x0, y0, x1, y1] in the sheet's px from the top left (the ends not in it; it may run past the sheet's edges). |
| `troubledLayers(c, texture)` | what keeps texture `texture`'s layers from being drawn, or null when they can be, or it isn't painted in layers. |
| `stackDrawer(d, c, texture, laid)` | texture `texture`'s layers as a drawer of their picture's tiles, in full color, as the layers are now (what Commit now would reduce to the sheet): |
| `laidLayers(d, c, texture, have, asIf)` | the face-set masks and gradients texture `texture`'s layers show, by layer id, for stackDrawer, so a worker can lay them out (about 0.7 s on a 2048 px sheet) and the page only draw. |
| `layStep(d, c, texture, asIf)` | works out one slice (some 50 ms) of the masks by shape texture `texture`'s layers show, and says how much is `done`, of how much. |
| `faceMarks(d, faces)` | faces by their corners, as a layer's mask names them (`{ faces }`, or the `faces` beside its `rules`), from faces by part and number. |
| `commitDue(d, c, texture)` | whether texture `texture`'s sheet is out of date with its layers (uncommittedTextures for one). |
| `warmCommitCheck(c, tiles)` | hashes up to `tiles` layer tiles that commitDue, hasUncommitted and uncommittedTextures would otherwise hash on their first call (each is 16 KB, about 0.13 ms), and answers true when none is left. |
| `misplacedLayers(d, c)` | the textures painted in layers whose place can't be their own, as a release that doesn't know layers moved the slots: the slot holds no image, or another texture is there. |
| `misplacedNotes(d, c)` | what to tell the user of misplacedLayers when a design is opened, a sentence or two each. |
| `hasUncommitted(d, c)` | whether any texture's sheet is out of date with its layers (uncommittedTextures has one). |
| `commitAll(d, c)` | what brings every sheet up to date with its layers: commitTextures' one edit, or none when no sheet can be. |
| `pixelDelta(before, after)` | what changed between two sets of layer pixels, tiles compared as objects. |
| `applyPixels(p, d)` | the pixels after pixelDelta's changes; what they don't name stays the same objects. |
| `layerRecords(c)` | the file of each paint layer and painted mask this version can use, once each, with the hash the design records for it (null for none). |
| `readLayerFiles(c, files)` | the pixels and hashes of the paint layers that aren't loaded, from what was read of their files by the path the companion gives each (one file at a time, say), and those the user should know of. |
| `olderSheets(d, c, loaded, changed)` | the names of the textures, whole now that the files `loaded` are in, whose sheet wasn't drawn from their layers, where one of these came from a file in `changed`. |
| `layerNotes(trouble, older)` | what the user reads of the layer files in trouble, one line for all in the same trouble, and of the textures whose sheet may be older than their layers. |
| `tilesToPack(pixels, files)` | how many tiles of those layers a recovery copy still has to pack, about a millisecond each. |
| `layerPng(r)` | the PNG a layer's file holds. |
| `planAtlas(d, c, target, opts)` | what atlasTextures would do, changing nothing: the sheet, density, waste, costs, slots freed, tiling baked flat, faces refused; the sheet as a PNG. |
| `autoDensity(d, c, areaFt2, role, depth)` | Auto's px per foot for a new sheet of that area, its size and costs, and the cap that bound. |
| `seenFaces(d, faces)` | the picked faces seen from outside their parts (26 directions), as `part/state or -/face`, sorted. |
| `renderUV(d, c, faces, opts)` | the 2D UV editor's picture of the picked faces as a PNG (their texture, on the Effects layer the first face's effect frame as the view shows it paused (`frame` names it), or a checker; island edges; pinned corners), the slots the … |
| `uvLayoutImage(d, c, texture, opts)` | the UV islands of every face that shows texture `texture` as a PNG of the texture's own size (a piece of a shared sheet's: the piece), for painting over in another program: their lines, clear behind them. |
| `uvIslands(d, c, faces, layer)` | the picked faces' UV islands on a layer (Base by default): ids, faces, bounds, areas, px per foot, stretch, pinned. |
| `faceFigures(d, c, faces, layer)` | each picked face's px per foot and stretch on a layer (Base by default), as an island of that face alone measures, with `target`, the px per foot Auto aims at for its part (the hull's from boarding distance, a kit piece's from … |
| `faceTextures(d, c, faces)` | the textures of the list the picked faces show, each once: its id, name, whether it is a picture (never tiled), whether moving its UVs would change its look, and how many of the faces show it, over how much of the ship. |
| `densityTarget(role)` | the px per foot Auto aims at: |
| `seamEdges(d, c, faces, layer)` | the edges picked faces share that aren't joined: |
| `seamEdgeSteps(d, c, faces, layer)` | seamEdges as a resumable job, for a caller that must stay responsive (the app's document worker). |
| `hasAuthoredPixels(d, c, texture)` | whether moving the UVs of texture `texture` (an id) would change how it looks: a picture or a stored image, not a library texture or a repeating Surface. |
| `paletteReport(d, c)` | each texture of the list (kind, place, faces, bytes, whether its source is gone), each slot (pinned, what it holds, 'free' when no face uses it, size, depth, faces, bytes, lent when only default floors and ceilings show it), the … |
| `planPack(d, c, sources, opts)` | what packPalette would do, changing nothing: the edits, the palette before and after, the slots freed, each sheet (its PNG and each piece's rect), every color reduction with its error, the pieces kept apart and why, and notes. |
| `previewImage(src, opts)` | what an image (PNG bytes, or { w, h, rgba }) becomes when it comes in at `opts.depth` ('auto': |
| `visibleError(before, after)` | whether changing one PNG into the other (same size) shows, by the visible-error rule, with its score. |
| `guessKind(png)` | 'surface' for an image that tiles (opposite edges match, not a picture on a plain field), else 'picture'. |
| `doorDefaults(d, c, ids)` | what makeDoor would use for the parts `ids` with no options: |
| `doorSideChoices(d, c)` | every room void a door's side can be, in id order: |
| `doorRecordOf(c, id)` | what the door builder kept about door `id` (its motion, preset, sides and helper parts), or null. |
| `leafFrame(faces, front)` | the frame of a door leaf made of `faces`: n (the way it faces), t (along its width, the viewer's right seen from the front), up, its center and its width, height and thickness. |
| `storedStates(d, id)` | door or landing gear `id`'s stored states, as the game's designer lists them in its state combo: |
| `doorInfo(d, id)` | what the view and the door panel show of door `id`: |
| `doorNarrowNote(size, preset)` | the note for a leaf narrower than its preset by more than 0.5 in, or lower than 2 m; null when it is fine. |
| `nameDoorSides(text, names)` | `text` with each of makeDoor's sentences about sides given the other way round (its note and its refusal) said again with the sides named by `names`, keyed by a side's id ('12') or 'outside'; a side it doesn't hold keeps … |
| `doorAddedNote(added)` | the note makeDoor gives when a rebuild adds helpers the door lacked ('doorwayVoid', 'hullVoid', 'walkPath', 'switches'), naming them. |
| `partModule(d, id)` | the module station, console or turret `id` holds, every module that fits it, and for a shield or sensor station whether the ship uses it (a ship uses one, the lowest id's). |
| `crewRoles(d, o)` | who crews a spacecraft: a row per station, console and turret, the flight jobs no station does, whether it can fly itself (navigator, helm and engineer stations crew can reach) and whether an officer can run its orders (an … |
| `volumeName(key)` | a volume's name as the game's dialog says it: |
| `allocations(d)` | a spacecraft's volumes in the order the game's rule visits them (armor, bays, capacitor, cryo berths, FTL drives, fuel, hold, life support, maneuver drive, power plant, sensors, shields, framework), one for each bay and FTL drive … |
| `allocatedTotal(a)` | what the volumes add up to, in cubic meters. |
| `fitToHull(a, hullVolume)` | the volumes made to add up to `hullVolume` by the game's rule with no slider held, and what moved; what fitVolumes would store. |
| `storeHullVolume(d)` | the design with the hull volume measured now in its stored figure; the same design when that figure is right or the volume isn't measured. |
| `moduleInfo(cid)` | the ship module with this commodity id, or null when it isn't one a user picks. |
| `moduleIconFile(cid)` | the file name of the game's small picture for a ship module, as its Design Properties list shows it beside the module's name (OpenShoresMain@1c4a45c src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:846, the commodity's … |
| `modulesFor(slot)` | the modules one of the six design-level slots takes ('hull', 'powerPlant', ...), by id. |
| `modulesForSystem(system)` | the modules a ship system or design slot takes ('shield', 'ftl', 'weapon', 'weaponBay', 'turret', 'transporter', 'sensor', 'medic', or any DESIGN_MODULE_SLOTS name), by id. |
| `sampleSurface(d, part, rays)` | casts `rays` against part `part`'s surface, returning the nearest hit (point, normal, face index, distance) for each ray, or null when it misses. |
| `shipReport(d, o)` | the game's ship report of a spacecraft, every module and the report at `quality` (1 to 255) in place of the design's Min Quality; null when its properties can't be read. |
| `combatReport(d, o)` | the report's hit points, armor, shields, bays and turrets at `quality`; null as shipReport. |
| `reportLines(d, o)` | the game's report as it prints it, by section in its order, at `quality` (the design's Min Quality when left out); `sections` picks some of REPORT_SECTIONS. |
| `qualityGap(d, quality)` | the checks that block Finalize at the design's Min Quality and pass at `quality`: the ship works with parts of that quality, and the game still refuses it. |
| `systemChecks(d, o)` | the ship-system checks alone (volumes, modules and what they give: maneuver drive, power plant, capacitor, fuel, life support, FTL, sensors, shields, bays), at the design's Min Quality or `quality`, the size checks left out: what … |
| `qualityOf(c)` | the quality the design's numbers are worked out at: the companion's, or DEFAULT_QUALITY. |
| `newPartTypeOf(c)` | the part type Shift+A last added a shape as, 'Hull' or 'Mesh', or null when none was chosen. |
| `guideStepsDone(c)` | the ids of the guide's steps ticked for this ship, those of a newer guide too. |
| `ownedStates(d, c, key)` | each part Drydock keeps for room or link `key` and what it is now: |
| `loosePieces(faces)` | the loose pieces of one part's faces, as stored face numbers: faces sharing a corner (welded at FUZZ) are one piece; each piece ascending, the pieces in the order of their first face. |
| `handEdits(edits, companion)` | the edits as the user's hand and Claude's session make them: liveSymmetryEdits with the companion's symmetry first, then, when they name a part that is a linked copy (the companion's links), the result as one withLinked over the … |
| `liveSymmetryEdits(edits, live)` | `edits` as one withSymmetry when any of them is one of LIVE_SYMMETRY_OPS on a part with an entry in `live` (the companion's symmetry): a link { part, axis, at, keep } for each such part (its first argument, or any id in its ids … |
| `liveSymmetrySkipped(edits, live)` | the parts with an entry in `live` that `edits` changes and that no withSymmetry in it links, ascending: what liveSymmetryEdits left alone because the list already held a withSymmetry. |
| `liveSymmetryText(sym)` | a part's live symmetry in words, "x = 0 m, +x kept", as the app shows it (the tools give it in feet). |
| `isMirrored(faces, sym, tolFt)` | true when every corner of `faces` (one part's mesh) has its mirror across `sym`'s plane within `tolFt` feet of a corner: the part is symmetric about it. |
| `sideOfPlane(p, s, tolFt)` | which side of a mirror plane point `p` is on: |
| `mirrorPoint(p, s)` | point `p` mirrored across the plane { axis, at }; a point on the plane stays where it is. |
| `mirrorDirection(v, axis)` | direction `v` mirrored across a plane square to `axis`. |
| `mirrorMatrix(m, s)` | S·M·S, with S the mirror across the plane { axis, at }: the move `m` as seen in the mirror. |
| `livePlaneFor(faces, axis)` | the plane live symmetry takes on a part of `faces` square to `axis`, as the app's switch and keep_symmetric turn it on. |
| `identity()` | the identity matrix, which moves nothing. |
| `translation(v)` | a matrix that moves by `v` = [dx, dy, dz] feet. |
| `scaling(s)` | a matrix that scales by `s` = [sx, sy, sz] about the origin. |
| `rotation(axis, degrees)` | a matrix that turns by `degrees` about `axis` ([x, y, z], any length) through the origin, right-handed. |
| `multiply(a, b)` | the matrix that applies `b` first, then `a`. |
| `applyPoint(m, p)` | point `p` moved by matrix `m`. |
| `box(min, max)` | an axis-aligned box between corners `min` and `max`: six quads facing out. |
| `wedge(min, max, slope)` | a right-angle ramp filling the box `min`..`max`: its floor is the box's bottom, and its top slopes from the floor up to the box's top at the side `slope` names ('x+': full height at max x; 'x-', 'y+', 'y-'). |
| `cylinder(c, r, h, segments, opts)` | a cylinder about +z, its base circle centred on `c`, radius `r`, `h` tall. |
| `cone(c, r, h, segments, opts)` | a cone about +z, its base circle centred on `c`, radius `r`, its point `h` above. |
| `sphere(c, r, segments, rings, opts)` | a sphere centred on `c`, radius `r`, `segments` round and `rings` bands from pole to pole. |
| `capsule(c, r, h, segments, opts)` | a capsule about +z, its bottom pole at `c`, radius `r`, `h` tall overall (h ≥ 2r). |
| `torus(c, R, r, segments, sides, opts)` | a torus about +z centred on `c`, ring radius `R`, tube radius `r` (r < R). |
| `extrude(profile, from, to, axis)` | a closed prism, the 2D `profile` (corners [u, v] in the plane across `axis`: |
| `loft(sections, axis, opts)` | a closed solid through cross-sections [{ profile, at }, ...] along `axis` ('z' by default), in order along it; every profile has the same number of corners, starting at the same corner, and the same winding. lengthwiseStrips (2 … |
| `revolve(profile, axis, segments, sweepDeg, opts)` | a solid of revolution, the closed `profile` (corners [distance from the axis, place along it]) turned about `axis` through `sweepDeg` degrees (360 by default) in `segments` steps. |
| `mirror(faces, plane, at)` | `faces` mirrored across the plane `plane` = `at` (0 by default), still facing out. |
| `array(faces, count, step)` | `count` copies of `faces`, the first in place, each `step` ([x, y, z]) further on. |
| `mesh(vertices, polys)` | faces from `vertices` ([x, y, z] each) and polygons (lists of vertex indices, counter-clockwise seen from outside). |
| `roundedRectProfile(width, height, radius, segments)` | a rectangle `width` (u) by `height` (v) feet centred on the origin as a profile, counter-clockwise. |
| `chamferedProfile(points, chamfer)` | the closed polygon `points` ([u, v] corners) with every corner cut by `chamfer` feet, or by the matching number of a list (0 leaves a corner sharp). |
| `splineProfile(control, opts)` | a closed curve of `points` points through the [u, v] `control` points: a centripetal Catmull-Rom spline through all of them (the default, 'catmull-rom'), or 'bezier', a cubic Bezier with controls as end, handle, handle, end, ... |
| `mirrorProfile(half, axis)` | a whole profile from `half`, a run of [u, v] points from the axis round one side back to the axis (both ends on it), mirrored across the v axis ('v', the default) or the u axis ('u'). |
| `resampleProfile(profile, count)` | `profile` with extra points added until it has `count`, at least its own number and at most MAX_PROFILE_POINTS. |
| `ellipseProfile(width, height, segments)` | an ellipse `width` (u) by `height` (v) feet centred on the origin as `segments` points (16 by default, 3 to 256), counter-clockwise from (width / 2, 0), evenly spaced in angle: the points of the { ellipse } section form. |
| `profilePoints(spec)` | the points a section (a ProfileSpec: a list of [u, v] points, or { roundedRect }, { ellipse }, { spline }, { mirror } or { chamfered }) gives a loft, checked and counter-clockwise, so a caller can count them. |
| `blendProfiles(a, b, t)` | the profile a fraction `t` of the way from `a` to `b`, point by point. |
| `offsetProfile(profile, distance)` | `profile` moved `distance` feet outward (inward when negative) with mitred corners. |
| `profileBends(profile, creaseDeg)` | for each point of `profile`, { corner, bendDeg, hard }: how far the outline turns there in degrees, and whether the game's smoothing will show it as a hard edge (a turn past `creaseDeg`, which is SMOOTH_CREASE_DEG, 40 degrees, by … |
| `sectionLoft(spec)` | a closed solid through 2D sections, each a ProfileSpec (a list of [u, v] points, or { roundedRect }, { ellipse }, { spline }, { mirror } or { chamfered } with the arguments of the profile function of that name). |
| `sliceFaces(faces, plane, opts)` | `faces` sliced by `plane` ({ point, normal }). mode 'trim' (the default) keeps the side the normal points away from: faces past the plane and faces lying in it are dropped, and each loop the cut leaves is capped with a flat face … |
| `booleanFaces(a, b, mode, opts)` | two closed solids combined: |
| `mergeFlatFaces(faces, opts)` | neighbouring faces in one plane (within maxDeg, 0.3 by default) with the same attributes and one texture map are merged: the points inside such a region that nothing else uses, shaded flat, are dropped and the region triangulated … |
| `plateFaces(host, plate)` | a raised plate (see PlateSpec) on `host`, a closed solid, as one closed shell of its own: its base sunk into the host, walls up through the skin, and its top following the skin `lift` above it, the top and base triangulated whole … |
| `loopCutFaces(faces, edge, opts)` | `faces` (one part's mesh) with loops cut round the ring of four-sided faces through `edge` ({ a, b } or { near }). |
| `meshTopology(faces)` | one part's welded view, as the hull tools see it: |
| `edgeLoop(faces, edge)` | the edge loop through `edge` ({ a, b } or { near }) as Blender selects one, as { a, b } edges in walk order, `edge` first: from each end, on across points with exactly four edges, none of them open, taking the edge that shares no … |
| `faceLoop(faces, edge)` | the face loop through `edge` ({ a, b } or { near }) as Blender selects one: the ring of four-sided faces crossed through it, as stored face numbers ascending; a bent quad stored as two tri faces gives both. |
| `similarFaces(faces, seeds, by)` | the indices of `faces` alike to any of the faces `seeds` names, ascending, the seeds included, as the game stores faces: by 'paint', the same stored theme and paint alpha (and for a face with no theme the same paint colour), … |
| `slotsOfPart(d, id)` | the palette slots part `id`'s faces show, every state's faces counted (as slotReport counts them), ascending; [] for a part with no faces. |
| `partsOnSlots(d, slots)` | the ids of the parts with at least one face (in any state) on one of the palette slots `slots` (0 to 14), ascending. |
| `staleNormalCorners(faces)` | how many corners of `faces` (one part's mesh) store a normal more than 25 degrees (Drydock's threshold) from the one their surface gives: what an edit-mode move relights them to with every point moved. |
| `pushPullFaces(faces, region, opts)` | `faces` (one part's mesh) with the faces at indices `region` moved `opts.distance` feet (positive outward), each face square to itself ('normals', the default) or all along `opts.direction` [x, y, z], and walls grown from the … |
| `insetFaces(faces, region, opts)` | `faces` (one part's mesh) with the faces at indices `region` inset by `opts.width` feet, as the inset edit does: one border round the region's edge ('region', the default) or one round each face ('each', the whole part allowed). |
| `subdivideFaces(faces, opts)` | `faces` (one part's mesh) subdivided as the subdivideParts edit does: |
| `bevelFaces(faces, edges, opts)` | `faces` (one part's mesh) with the edges `edges` picks beveled ({ edges: [...] } or { sharperThanDeg, within? }), as the bevelEdges edit does with `opts` ({ width, segments?, profile? }): a round or chamfered strip in place of … |
| `filletFaces(a, b, opts)` | the closed solids `a` and `b` joined with a fillet of `opts.radius` feet (`opts.segments`, 1 to 64, steps to a section; `opts.paint` 'a', 'b' or 'split', whose paint the strip takes), as the filletParts edit does it: their union … |
| `bridgeFaces(a, endA, b, endB, opts)` | `a` (one part's mesh) with a tube from `endA` ({ region: [face numbers] }, removed, or { opening: |
| `deformFaces(faces, deform, range)` | `faces` (one part's mesh) tapered, twisted or bent over `range`, as the deformPart edit does. |
| `decimateFaces(faces, opts)` | `faces` (one part's mesh) decimated as the decimateParts edit does one part, joins aside. |
| `shellFaces(faces, opts)` | `faces` (an open surface) given an even thickness, as the shellPart edit does: a closed solid facing out. |
| `symmetrizeFaces(faces, sym)` | `faces` (one part's mesh) made whole from one half, as the symmetrizePart edit does without a twin: split at the plane where they cross it, corners within 3 mm moved onto it, the far side and faces in the plane dropped, the kept … |
| `radialArray(faces, count, axis, opts)` | `count` copies of `faces` turned about the line along `dir` ('x', 'y', 'z' or a direction [x, y, z]) through `through` (the origin by default): copy k by k * 360 / count degrees, or, when `sweepDeg` is under 360, by k * sweepDeg … |
| `transformFaces(faces, m)` | `faces` moved by `m` as transformParts moves a part's: positions as points, normals by the inverse transpose, and under a mirror each triangle reversed so it keeps facing out. |
| `reverseFacing(faces)` | the same faces facing the other way (inner faces for a room, say). |
| `partReference(typeOrName)` | a part type's reference, by number or by name ('StationHelm', 'Helm Station', 'WalkPath'). |
| `partTypeName(t)` | a part type's name ('RoomVoid' for 72). |
| `newPart(d, type, geom, settings, opts)` | a new part of any type for the design (its lowest free id), not yet added: see addPart. |
| `getPart(d, id)` | the part the game holds under `id` (the last of that id in the file), or null. |
| `facesOf(d, id, state)` | part `id`'s faces; a door's, landing gear's, lift's or turret's in `state`, or in its current state when left out. |
| `shownFaces(d, id, state)` | the faces the game draws for part `id` as a ship in `state` (the Preview's when left out: doors as stored, gear extended), with the palette slot each face shows (`slots[i]` is `faces[i]`'s). |
| `stateShownFaces(d, id, state)` | door, landing gear, lift or turret `id`'s stored mesh for `state`, with the palette slot each face shows (shownFaces' rule): what the view's state preview draws in the part's place. |
| `readSettings(part)` | a part's settings and their values, by setting name; {} when its layout isn't known. |
| `readPads(part)` | a transporter station's or console's pad locations (m_PadLocs, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:7166); [] for any other part. |
| `setPads(part, pads)` | the part with these pad locations; a transporter station or console only. |
| `settingSpecs(part)` | the settings a part has, given its type and version: name, kind, choices and range. |
| `checkDesign(d, opts)` | every ship check the designer ports (the game's Finalize checks, then the designer's collision and pathing diagnostics), with the problems each found and their repairs. |
| `allChecks(d, opts)` | checkDesign with operatorNotes(design) added after its problems, so one call gives every check. |
| `previewImport(d, data, opts)` | what importMesh(data, opts) would make in `design` and what it would cost, changing nothing: |
| `exportFaces(d, ids)` | how the faces of parts `ids` (null: as exportMesh) go into an OBJ file. |
| `exportMesh(d, ids, opts)` | parts `ids` (null: every Hull and Mesh part the game holds) as a model file's bytes, changing nothing. |
| `problemKey(p)` | a problem's identity across edits, as text: its id, its part ids sorted and its points rounded to 0.01 ft. |
| `checkDelta(before, after)` | which problems the later check added and which it resolved, matched by problemKey, with the number in both: |
| `explainProblem(p)` | a problem as plain text: its title, its detail, then what to do. |
| `operatorNotes(d)` | the notes on stations whose operator is badly placed: seated at the floor (the game sinks them into it) or with no seat under them (it draws none), standing above the floor, in a wall or no room, facing away from the screen, with … |
| `fitReport(d)` | how the interior fits the hull: each room's vertices outside it, headroom and tight clearances, and the scale that fixes it. |
| `render(d, opts)` | the design drawn from one view, as PNG bytes. |
| `renderWithNotes(d, opts)` | render, with notes on what the picture can't show as the game does: the texture library not found, a palette slot whose image can't be decoded, a palette image left out because the palette's images take too much memory. |
| `contactSheetWithNotes(d, views, opts)` | contactSheet, with renderWithNotes' notes, each once. |
| `renderWithDescription(d, opts)` | renderWithNotes' picture with a plain-text description of it, for a reader that can't see it. |
| `contactSheetWithDescription(d, views, opts)` | contactSheetWithNotes' sheet with a description: each tile's view and visible parts, then the overlays, the problem markers by tile and the notes, as renderWithDescription's. |
| `contactSheet(d, views, opts)` | several named views tiled in one PNG, all at one scale so they compare. |
| `atlasMaterial(spec, where)` | a bake material given as fields, as bakeAtlas's material callback returns it: |
| `atlasMark(spec, where)` | a bake marking given as fields, as bakeAtlas's marks take it. |
| `slotReport(d)` | each of the 15 texture palette slots in order: library texture, custom image or empty; how many faces use it (door, gear, lift and turret states included); and for an image its size, PNG bytes, decoded memory bytes (4 a pixel for … |
| `faceSlot(face)` | the palette slot (0 to 14) a face shows, as the game reads its texture index: the slot to ask imageSizeOf about. |
| `imageSizeOf(d, slot)` | the [width, height] in pixels of what palette slot `slot` shows: its stored image's own size, or its library texture's real one (most are 256 x 256, not all: |
| `libraryTextureRule(id)` | how the game loads library texture `id` (AuTextureLibItem::LibraryTexture, OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:672-692): the id whose image shows (an id past the end, or not an integer, shows 0), whether v … |
| `libraryTexturePng(id)` | the PNG bytes bundled with Drydock for library texture `id` (the image of libraryTextureRule(id).shownId, the official file unchanged); null without Node or when the file can't be read. |
| `libraryTextureImage(id, png, maxSize)` | `png` decoded as the game loads library id `id` (RGBA, top row first, Old Spacecraft's alpha cut applied before any mip level is made), at the largest mip level whose sides are both at most `maxSize` (default: no limit); `level` … |
| `slotSources(d)` | what each of the 15 texture palette slots shows, by the palette's bytes alone (decoding is the renderer's): |
| `ownPicture(d, part, opts)` | what part `part` (by id) shows on its slot-0 faces instead of the palette, as the game's designer draws it (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:4382-4451, 5144-5148): |
| `drawnInDesigner(d, part)` | whether the game's designer draws part `part` (by id) at all: false for an old-style console (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:4316-4323) and for an item or vehicle spot set to a commodity with … |
| `sketchPath(d, part)` | the path of the image Sketch part `part` (by id) names, as the design stores it (a path on the computer that made it); null for another part or one naming none. |
| `ownTextureImage(d, part, opts)` | the pixels of part `part`'s picture as core's renders sample it in the 'edit' look (RGBA, top row first; pictures clamped both ways and mipmapped, names clamped without mip levels), with `key` as ownPicture gives it. |
| `stepEffectClock(clock, ms, roll)` | the effect clock at `ms` (ms since the epoch) as the game's designer steps it: the sequential frame (int)((float)(ms mod 1000 / 1000) * 6), and a new random frame from roll() (a whole number 0 to 5) until it differs from the … |
| `effectImage(effect, state, clock, ms, design)` | the frame file surface effect `effect` shows ('EffManeuver3.png', 'EffFTLLow1.png'), or null for none: life support, the power plant, transporter pads and the capacitor show the sequential frame, the rest the random one; Live … |
| `memoryPercent(bytes, limit)` | the memory figure's whole percent of the limit as the game's report works it, truncated (99.6% is 99). |
| `effectFrameImage(file)` | effect frame `file` (a name effectImage gives, 'EffManeuver3.png') as core's renderer samples it, decoded from the copy bundled with the core: |
| `cornerEffect(extra)` | a corner's effect UV (where the surface effect's frame lands) and effect intensity, from its extra bytes (a face corner's `extra`), as core's renderer reads them: |
| `tiledFaces(d, c, ids, scaled)` | the faces of the parts that still wear a new part's texture at its own size, which a resize keeps: more tiles, not larger ones. |
| `slotsUsed(d, c)` | how many palette slots the design's faces use, every state of a door, gear, lift and turret counted (paletteReport's `used`, without the rest of its work); null when a state part doesn't decode. |
| `sketchMissWhy(why)` | why a Sketch part's image wasn't read, 'refused' (outside what may be read), 'missing' or 'tooLarge' (past 64 MB), in the words a render's note gives; pass them as RenderOptions.sketchMisses. |
| `designerFaces(d, part, opts)` | the faces the game's designer draws of part `part` (by id), in the order it draws them, with doors and landing gear in their stored state (the mesh each stores for it), with each face's palette slot (`slots[i]` is `faces[i]`'s, … |
| `faceColours(d, part, opts)` | each face of designerFaces(design, part, opts) (`face` is its index there) and the color core's renderer gives it before lighting, at one probe point: the reference a viewer is checked against. |
| `cornerGlow(extra)` | a corner's glow color from its extra bytes (a face corner's `extra`), [r, g, b] 0-1, as core's renderer reads it; black for a corner storing none. faceColours' `vertexGlow` is the mean over a face's probe triangle. |
| `litFaceColour(c, light)` | face colour `colour` (a faceColours entry) under light factor `light` (0 to 1, each channel), 0-255, as the game combines them in stored values: round(colour × min(1, mix(light, 1, glow) + vertexGlow[k])), in 32-bit floats … |
| `editLights()` | the lights the game's designer lights a design with in its edit view: its three suns, fixed in the design's frame 10,000 ft out (DaDesignBase::GetRenderLightsRecursive, OpenShoresMain@1c4a45c … |
| `editLight(o)` | the light, 0 to 1 per channel, the designer's edit view gives a corner at `o.point` (design space) with unit normal `o.normal`, seen along unit `o.toEye` (from the point to the eye) by an eye whose back (unit, toward the viewer) … |
| `paintOfAttr(attr, themeColors)` | facePaint from a face's attribute bytes alone (a face's `attr`), for a caller holding no whole face: the same [r, g, b, amount] facePaint gives a face with those bytes. |
| `uvReport(d, faces, imagePx)` | how the faces' UVs lay out (`allBreaks` is what an acceptance test bounds: |
| `pngSize(png)` | a PNG's [width, height] in pixels, read from its header without decoding it. |
| `pictureSize(bytes)` | a PNG's or JPEG's [width, height] in pixels, read from its header, a photo upright as it is seen. |
| `readPicture(bytes, opts)` | the pixels of a PNG or JPEG as { width, height, pixels }, 4 bytes a pixel, rows from the top: pixel (x, y) starts at (y * width + x) * 4. |
| `pictureZoom(bytes, region, opts)` | a region [x, y, width, height] of a PNG or JPEG enlarged, as a PNG: each pixel a square with sharp sides, with a ruler in the picture's own pixels along the top and the left. opts.maxSide is its longer side with the ruler, 64 to … |
| `pictureEdges(bytes, from, to, opts)` | every edge a line across a PNG or JPEG meets, in order: its place `at` [x, y], how far `along` the line it is in pixels (to about a tenth), and the colors before and after it. |
| `pictureOutline(bytes, opts)` | where the shape in a PNG or JPEG starts and ends along rows or columns (opts.along), in pixels: |
| `pixelsPng(width, height, pixels, palette)` | a PNG of pixels you worked out, rows from the top: the way a script draws a picture of its own, for addLayer's or setLayerImage's `png`, or a new picture of applyTexture's. |
| `resizeToLimit(png, limit)` | the PNG scaled down, keeping its aspect ratio, so neither side is over `limit` pixels (default 2048, the size Drydock writes a palette image up to: the game's own limit; at most 4096, the size a reference picture is kept at); one … |
| `tileNoise(width, height, cells, opts)` | soft, seeded noise that repeats without a seam both ways, as gray pixels: a byte each, rows from the top, the darkest 0 and the lightest 255. |
| `drawPicture(picture, opts)` | a picture of any size (1 to 2048 px a side, each side by itself) drawn from a list of simple steps, bottom first, as a palette PNG (more than 256 colors: full color). |
| `imageBudget(what)` | a count for a host call that reads PNGs and generates textures before handing them to the core (a tool's plan_textures or paint_atlas_sheet), against MAX_IMAGE_PIXELS, the same budget the core's own image calls keep. |
| `renderScreen(layout, style, opts)` | a display screen as PNG bytes: |
| `screenPlate(screen, opts)` | the faces of a thin closed plate cut to the outline of `screen` (renderScreen's result, or any { size, outline, flat }): rounded where the art is, a rectangle where it isn't. |
| `bakeAtlas(d, faces, opts)` | paints the atlas sheet for faces atlasUV has laid out, with nothing done by hand; faces that aren't one atlas (two slots, UVs outside 0-1, overlapping islands) are refused. |
| `decal(d, target, region, opts)` | an edit adding a Decal part (type 65, the game's own decal: drawn after solid faces, blended) holding one quad over `face`: centred at `at` on the face's plane, `sizeFt` [width, height] feet, its top toward world up turned … |
| `markingLayer(d, marks, opts)` | the marking layer, for unique markings over tiled plating. |
| `planPalette(d, requests, opts, companion)` | packs a whole design's textures into the 15 palette slots. |
| `gameTexturesOf(d, companion)` | gameTexturesOf(design, companion) or gameTexturesOf(bytes): which images of a design, or of a .SoH file by the companion inside it, hold pictures made from textures of the game's library, as text for pasteParts and placeKit, … |
| `roomOffers(d, companion, edits)` | what can make room on the palette for `edits`, which are refused for want of slots (SohError.noRoom) though all was done that changes nothing on the ship; null when they go through, or are refused for another reason. |
| `isSolid(d, p, s)` | whether point `p` is solid to crew in the state: inside a barrier, or inside a solid part and in no void. |
| `isInsideHull(d, p, s)` | whether point `p` is inside the hull (room voids don't cut the hull; hull and environment voids do). |
| `isInsideVoid(d, voidId, p, s)` | whether point `p` is inside void part `voidId`; false when it is no void. |
| `voidContaining(d, p, s, kinds)` | the id of the first void (of `kinds`, by default any) holding point `p`, or null. |
| `voidWalls(d, voidId)` | the visible walls round room void `voidId`, as faces with the ids of the parts they are in: its Room part's faces, or, for a void with no Room part, the Mesh parts that wall it in (community designs build walls from Mesh parts), … |
| `pathBlocked(d, a, b, s)` | whether a straight move from `a` to `b` is blocked, as the game steps it. |
| `pathBlocker(d, a, b, s)` | where a straight move from `a` to `b` is first blocked, and the part blocking it; null when it isn't. |
| `windowSight(d, eye, opts)` | what an eye at point `eye` sees out of. |
| `viewCone(d, eye, opts)` | how much of outside an eye sees: whole degrees left, right, up and down of where it looks (opts.aim, default forward) without a break, the `farthest` it sees out at all each way past any bars, and the `share` of the half of the … |
| `route(d, from, to, s)` | how an NPC gets from `from` to `to` over the walk paths: whether it can, and the points it walks. |
| `pathGraph(d, s)` | the design's walk-path network: nodes (joined within 1e-5 ft) and the segments usable in the state. |
| `closestPathNode(d, from, s)` | the pathGraph node an NPC at `from` walks to first (the nearest path end in sight), or null. |
| `liftStops(d)` | every lift stop, and whether the game links it at Finalize (and why not). |
| `designProperties(d)` | what the game's Design Properties dialog shows: the name, the description as text, the structure, the streamlining and the two orientations by name ('' for no name or description; a value the dialog can't show comes back as its … |
| `hullVolume(d)` | the hull's volume in cubic metres as the game measures it at Finalize; null when it isn't measured. |
| `hullVolumeParts(d)` | the three estimates the game's HullVolume takes the least of, in cubic metres (AuScParts::HullVolume, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5252-5285): |
| `gridCountAt(d, offsetFt)` | the grid corners the hulls would hold if the whole design were moved by `offsetFt` feet, as hullVolumeParts(moved).voxels counts them, without moving it (each hull keeps its silhouette; its grid is rounded again on the game's … |
| `searchOffset(d)` | the off-grid offset, under a meter on each axis, that gives the hulls the most of the game's whole-meter grid corners: one offset tested inside each interval between the events where the count can change, at most 1,024 counts, … |
| `volumeSuggestions(d)` | what Finalize would do to raise the hull volume of `design`: its off-grid offset, and notes on why there is none. |
| `finalNotes(d, c, offset)` | the companion's text for the design's final copy, which finalizeCopy moved by `offset` feet. |
| `finalizeRefusals(check)` | what refuses Finalize in a check: each blocking problem, and each blocking check that couldn't run. |
| `finalizeCopy(d, c, opts)` | the finalize pass, on a copy: the paint sheets committed first (hasUncommitted, commitAll; a sheet that can't be committed keeps its last picture, with a note naming it), then the off-grid offset, the measured hull volume stored … |
| `compressedSizeCheck(d, opts)` | the game's compressed-size check, AuBpV2::CheckSize (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.cpp:466-471), as Finalize and checkDesign run it. |
| `exactCanMatter(compressed)` | whether the game's own compressed size (zstd at level 19) could change what a check made with `{ exactCompressed: false }` says. |
| `memoryBreakdown(d, opts)` | the design's memory as the game's Finalize counts it (AuScDesign::MemoryUsage, OpenShoresMain@1c4a45c src/lib/data/designs/auscdesign.cpp:3115-3138), split into the design's fields, the decoded images, the parts and the … |
| `shapeNotes(d)` | the shape notes alone, as checkDesign(design, { shapeNotes: true }) adds them: faces lit from behind, collapsed and sliver faces, T-junctions, void shells the inside test misreads, ragged seams, thin wedges, flat bands, shading … |
| `referenceFrame(view)` | the right (u) and up (v) of a picture put on the axis view `view`, facing the camera the renderer uses for that view, so the side a fit scores and the side the view draws agree. left: u [0, -1, 0]; right: [0, 1, 0]; front: [-1, … |
| `newReferencePlane(d, c, file, view, aspect)` | a new reference picture as the References panel makes one: the next id, `file` (relative to the design's folder), the frame of `view`, width the design's size along its right (10 m when it has none), height that times `aspect` … |
| `scaleReference(p, a, b, realFt)` | the plane scaled so the points `a` and `b` ([right, up] feet from its origin, as picked on the picture) are `realFt` apart, about `a`: the picture's point at `a` stays where it is, and width and height scale together. |
| `transformReference(p, m)` | the plane moved by the affine matrix `m` (build it about a pivot): its origin moved, u and v turned and made unit and square again, width and height scaled by the matrix's stretch along u so the picture keeps its aspect. |
| `renameReferenceFilesIn(c, renamed)` | the companion with each reference picture whose file `renamed` names (old path to new, both relative to the design's folder) under its new name, and each texture of the list whose source file or original it names, or the same … |
| `cursorOf(c)` | the 3D cursor the companion keeps, in feet; [0, 0, 0] when it keeps none. |
| `withCursor(c, at)` | the companion with the 3D cursor at `at` (feet), for writing a document's companion with its cursor. |
| `fitToReference(d, refs, opts)` | how well the design's outline matches reference drawings of the ship, a view at a time, as `soh fit` scores it. |
| `heightAboveFloor(d, p, s, gravityUp)` | how far point `p` is above the floor under it, in feet, falling against `gravityUp` ([0, 0, 1] by default) through the voids that hold it. |
| `heightOfCeiling(d, p, s, gravityUp)` | how far the ceiling over point `p` is above it, in feet, climbing along `gravityUp` ([0, 0, 1] by default). |
| `measureDesign(d, q)` | the measure tool's facts as data, so Claude's measure and the app's measuring give the same numbers. |
| `designExtents(d)` | the hull bounds (its Hull parts) and the whole model's, by the check report's own rule, each null when nothing counts; no check runs. |
| `designTriangleCount(d)` | the design's triangles as the game counts them, the check report's triangleCount by the same function (every state of a door, gear or lift part; a bent quad as four); no check runs. |
| `isInsideFaces(faces, p)` | whether point `p` is inside or on the closed surface `faces`, as the game tests a void. |
| `openEdges(faces)` | the edges of `faces` that only one face uses (a closed shell has none), each as its two ends. |
| `nonPlanarFaces(faces)` | the indices of the faces that aren't flat. |
| `pathNetwork(d, s)` | the walk-path network as the checks see it, in pieces (connected sets of segments), with each piece's hull exits and the main piece: on a ship with no landing gear and a transporter, the piece most transporters walk to first; … |
| `isInsideShip(d, p, s)` | whether point `p` is inside some solid part's silhouette in the state, the test route picks its case by (AuScParts::Route, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7411-7412, and IsInsideObstructionModel, … |
| `explainRoute(d, from, to, s)` | route(design, from, to, state)'s own `ok` and `points`, with a leg per point (how it was walked, and the walk path, ladder path or lift it went along) and, when the route fails, why: no path end in a clear straight line from the … |
| `partStateIn(d, id, s)` | the state door or landing gear `id` is in for the design state (DOOR_STATES, GEAR_STATES, or a stored state such as a locked door's); null for any other part, or no part. |
| `isHidden(p)` | whether the part's header has the game's hide flag (BIT_HIDE) set. |
| `isLocked(p)` | whether the part's header has the game's lock flag (BIT_LOCK) set. |
| `partFamily(type)` | the base part type `type`'s class derives from in the game ('station', 'statePart', 'path', ...); null for an unknown type. |
| `partKindOf(type)` | where a part of `type` keeps its geometry ('list', 'quad', 'state', or 'path'); null for an unknown type. |
| `canTransform(d, id)` | whether transformParts can move part `id`; every part can since turrets move too (Systems S1 Task 3), so false only for no such part. |
| `crewSpots(d, id)` | where each part's crew are and the way they face, as the game places them: a station's operator, a console's user (a seat's height off its face), a turret's gunner, a berth's sleeper, a post's occupant, and a medic station's or … |
| `readCompanion(text, o)` | the companion file's text as a companion: |
| `companionText(value)` | plain JSON data as a companion file's text is laid out: two-space indent, each array of numbers on one line, a newline at the end. |
| `writeCompanion(c, o)` | the companion as the text of its file: keys sorted, two-space indent, a newline at the end, unknown keys and left-out entries written back. |
| `staleEntries(d, c)` | the entries of the companion that name a part the design doesn't hold (a station-set override, a probe end, a part name), or a hidden face of edit mode that matches none of its part's faces anymore (missing empty then), each with … |
| `stationSets(d, companion)` | each station's, console's, and turret's explicit set, by anchor id. |
| `stationSetOf(d, partId, companion)` | the station set part `partId` is a member of (stationSets); null when it is in none. |
| `turretSetSides(d, id, companion)` | which side of turret `id`'s set (stationSets) each member is on, by id: the gunner screen's (nearer its centre than the gunner's place) or the gunner's. moveTurretPiece brings the screen's side with the screen and the gunner's … |
| `libraryOf(c)` | the prop library the companion holds ({ id, next, props }), or null for a design that isn't one. |
| `propOfPart(c, id)` | the prop holding part `id` in a prop library, as { key, prop, member } (member its stable id), or null. |
| `libraryIdOfText(text)` | the library id in a companion file's text, or null when it holds no prop library (or isn't one to read). |
| `unlistedPartTypes(types)` | the names in `types` (PART_TYPES or more) whose number is in neither PROP_PART_TYPES nor PROP_REFUSED. |
| `propPartsProblem(d, ids)` | null, or why parts `ids` can't be a prop, naming the part: a part the design lacks, a part type a prop can't hold (PROP_REFUSED's words), a door helper whose door isn't among them, a lift door. |
| `roomGroupAt(d, p)` | the group of the Room part whose room void holds point `p` (the innermost when rooms nest), or null outside every room. |
| `placedPropsOf(c)` | the design's placed props ({ libraries, placed }), empty when it places none. |
| `placedPropsProblem(v)` | null, or why `v` can't be a design's placed props, naming the field: a library ref's path, id, palette or cached props (door records with stable ids, sides null); a placed prop's library, prop, frame, groups, parts, removed or … |
| `libraryPathProblem(path)` | null, or why `path` can't be a library ref: / between names, .. allowed, no drive or leading /, ending .SoH (any case). |
| `placedOf(c, id)` | the placed prop holding part `id`, as { key, placed, part }, or null. |
| `cachedParts(ref, prop)` | the cached prop `prop` of library ref `ref` as parts in the prop's frame, by stable id in member order, an object; empty when the ref keeps no such prop. |
| `propOverrides(d, c)` | each placed part of a linked prop whose paint or shape differs from the library as this design last read it, moved by its placement, by part id: |
| `propStatus(c, key, lib)` | each placed prop of library ref `key` by placed prop key: |
| `propFingerprints(lib)` | each prop of library `lib` (prop key to text) fingerprinted as propStatus compares it, so a page can tell which props changed since it last read the library: a rename, a prop moved whole or a slot no member uses leaves a … |
| `cachePart(p)` | `part` as a cached prop member: base64 of a one-part design saved under a fixed blank header. |
| `renameLibraryPathsIn(c, renamed)` | the companion with each library ref whose path `renamed` names (old relative path to new) under its new path; the same companion when none is. |
| `partsNamed(d, name, c)` | the ids of the parts whose display name (setPartName) is `name`, upper and lower case alike, in ascending order; none when no part has it. |
| `partName(c, id)` | part `id`'s display name (setPartName), or null when it has none. |
| `hiddenFaceIndices(p, c)` | the indices of the part's faces hidden in edit mode (hideFaces), ascending: each face whose corners all match a hidden face's within FUZZ (through a PointLookup). |
| `facesOfElements(p, e)` | the indices of the part's faces that `elements` reach, ascending, as Blender's edit-mode Hide takes them: points give every face using one, edges every face using one, faces themselves (any face selector), each with the tri face … |
| `newSketchId(c)` | the id a new sketch takes: |
| `sketchStrokesWorld(s, references)` | the sketch's strokes in world feet, each a list of points: a sketch on a picture through that picture's center, right and up as `references` (the companion's) has them, none when the picture isn't there; a world sketch as it is. |
| `sketchShown(s, references)` | whether the sketch is drawn, in the view and in render_view alike: not hidden, and when it is on a picture, that picture is in `references` (the companion's) and shown. |
| `picturePoint(plane, p)` | the point that many feet right and up from the picture's center, in world feet. |
| `probeEndPlace(d, end)` | where a saved probe's end is, as a route takes it: an `at` end's point, or a `part` end's first crew spot (crewSpots order, so a medic station's operator before its patient). |
| `companionPathOf(designPath)` | where a design's companion file goes: a final .SoH (any case) becomes .drydock.json, else .drydock.json is added. |
| `pathEnds(d, id)` | walk or ladder path `id`'s two ends; null for any other part, no part, or a path body that doesn't decode. |
| `faceAttributes(face)` | the attributes face `face` stores (theme colour, texture slot, opacity, paint, ...), decoded; a new object. |
| `facePaint(face, themeColors)` | the colour blended over face `face`'s texture, as [r, g, b, amount] from 0 to 1. |

### companion.ts

| Question | What it answers |
|---|---|
| `forgetCompanions()` | Everything known of the instance before (core.ts `restart`). |
| `companionOf(handle)` | The object for a companion's handle, as `designOf` is for a design's. |
| `withSent(c, sent)` | `c` with what a change sent: the page's own copy, with no module needed. |
| `sectionsOf(c)` | The sections of a whole companion, for one that is sent whole: the surface's without its paint and unsaved images (`Sent.pixels`, `Sent.images`). |

### core.ts

| Question | What it answers |
|---|---|
| `ready()` | Loads the module without holding the thread. |
| `core()` | The instance. |
| `isReady()` | Whether a call can be made at once. |
| `onLost(f)` | Calls `f` when the instance is lost; gives the call that stops it. |
| `restart()` | A new instance in the lost one's place, loaded with the next call (on a page: call `ready` again). |
| `askedSoFar(doc)` | What was asked of `doc` since it was opened, oldest first; of the document asked last when it is left out. |
| `giveOwnFont()` | Gives this copy of the core a font file of the user's, by the SHA-256 of its bytes. |
| `ask(fn, args)` | Runs a function of the api by its name (rust/src/api/ops/call.rs). |
| `standInstead(from, to)` | `to` in place of `from`, an object nobody else was given. |
| `isLive(v)` | Whether `v` stands for a design (companion, ...) of this instance that wasn't let go. |
| `dropLater(h, of)` | Lets a handle go after the call that is running, or with the next one: a result being read must not be interrupted. |
| `drop(v)` | Lets go of what an object stands for (a design, companion, trial or document): for whoever made it, when it is done with it. |
| `whenGone(v, f)` | Tells `f` when nobody holds `v` anymore, some time later. |

### design.ts

| Question | What it answers |
|---|---|
| `forgetDesigns()` | Everything known of the instance before (core.ts `restart`): its numbers mean other things in the next one. |
| `designOf(handle)` | The object for a design's handle: the one there is for its `rev`, when somebody still holds it (the new handle is then let go), or a new one. |
| `isHeld(d)` | Whether an object stands for a design of this instance (a plain design doesn't, nor one that was let go). |
| `partsOf(d)` | The parts of `d`, a list made once: each the very object an earlier design of this instance had for the same part. |
| `handPartsOn(d)` | Before `d` is let go (core.ts `drop`): a part another design has too is read there from now on. |
| `partOf(d, id)` | The part of `d` an id names (the last of that id in the file), or null; `getPart`. |
| `isOwn(v)` | Whether a value is the module's own and unchanged, so that it needs no copy when it is kept. |
| `withoutFaces(p)` | `p` without its faces, for a call that reads none of them: a part crosses whole, and a hull's faces may be a hundred thousand. |

### document.ts

| Question | What it answers |
|---|---|
| `command(given, one)` | A command of its data, checked as the module reads it. |
| `commandOf(e)` | The undoable Command an edit stands for, for the host's DesignDocument (doc.apply(commandOf(edit))). |
| `commandOfEdits(edits, label)` | One Command for several edits, so a document undoes them in one step: doc.apply(commandOfEdits(edits, 'build hatch')) adds one undo entry named `label`, and one undo() takes all the edits back. |
| `commandOfCompanionEdit(e)` | The undoable Command a companion edit stands for, for the host's DesignDocument (doc.apply(commandOfCompanionEdit(setPartName(81, 'Mast')))). |
| `commandWithCompanion(cmd, e)` | `cmd` with the companion edit `e` run after it, as one undoable Command under `cmd`'s label: a hand "Make symmetric now" (the part rebuilt and its switch turned on) is one undo step, and a refusal of either leaves the design and … |
| `commitSheets()` | committedSheets' commit as the one command a save settles (DesignDocument.settle): no undo step. |
| `settleHullVolume()` | storeHullVolume as the Command a host's DesignDocument.settle runs before it writes a design to disk, after commitSheets: no undo step, redo kept. |

### forms.ts

| Question | What it answers |
|---|---|
| `drawingOf(c, part)` | what a part was drawn with, a form's sections, a piece's outline or a body's points, lines and areas; null for a part that wasn't drawn. |
| `formState(d, c, part)` | whether a form is as its sections have it, or a body as its lines have it ('drawn'), or was shaped by hand or changed elsewhere since ('byHand'); null for a part with neither. |
| `formFaces(shape)` | the faces a drawn form has, in the ship, before anything is cut from it. |
| `standsOn(d, c, form)` | what stands on a form and goes along when it changes. |

### gear.ts

| Question | What it answers |
|---|---|
| `gearInfo(d, c, id)` | the pieces of landing gear `id`, whose each state is, its size by number of steps and its lowest points. |
| `gearDefaults(d, c, ids)` | what makeGear would make of parts `ids`, and what to tell the user first. |
| `gearHinge(d, part, elements)` | the hinge line along an edge, through two points, or through the middle of a round loop of edges. |
| `gearPose(d, c, id, at, spec)` | where each piece is at time `at` (0 landed, 1 flying): |
| `gearProblems(d, c)` | what the checks find in folding gear by its record. checkDesign has none of them, as it is given no companion. |
| `gearOutRefusal(c)` | why Finalize is refused while something of a gear is out, or null. finalizeCopy throws it. |

### groups.ts

| Question | What it answers |
|---|---|
| `belongings(d, c)` | what belongs to which part, by id, those with nothing left out. |
| `linesOn(d, c, parts)` | the panel lines on hulls `parts`, those that lie on other hulls too with only the faces on these. |
| `carriedBy(d, c, parts)` | of `parts`, those that an edit of another of them takes along by itself (what lies on it, what is attached to it, what stops people at it), each with the one it goes with in the end. |
| `volumeParts(d)` | the boxes Finalize added for hull volume, known by how it makes them; one that was moved or reshaped since isn't. |

### hands.ts

| Question | What it answers |
|---|---|
| `roomGrab(d, c, a)` | what of a room is at a place, or null where there is nothing of any. |
| `pullMeans(d, c, grab, to)` | what pullRoom would make of it. |
| `pullMade(d, c, grab, to)` | asked of the ship after a pull, the thing it made or moved, for the next pull to go on from; null where that is gone. |
| `netOfRoom(d, c, room)` | the points, lines and areas of what one sees of a room, as roomToBody would keep them; null for a room of a model or of the hull's inside. |
| `linkedWith(c, room)` | the keys of the rooms that follow this one and that it follows (duplicateRooms, arrayRooms), without its own. |

### interior.ts

| Question | What it answers |
|---|---|
| `partPlaces(d, c)` | where every part is, in the design's order: what a part is named by. |
| `roomList(d, c)` | every room, those Drydock keeps track of and those it found in the ship, each walked part once. |
| `twinOf(c, room)` | the key of a room's twin (pairRooms), or null for a room without one. |
| `upAt(d, c, room, at)` | the up that people have at a place of a room, which in a ring or a ball is another one at each. |
| `roomSides(c, room)` | the floors, walls and ceilings of a room by its record, drawn or not, as placeOn names them ("floor", "ceiling", 'p1.3'); a side can come several times. |
| `proposeRoom(d, at, c)` | a room for a closed space round the point `at` that has no walked part, with the openings it leaks through. |
| `notRecovered(d, c)` | what a lost companion file took with it, in words; empty when nothing was lost. |
| `roomEdges(d, c, room)` | every edge of a room's walked space in the ship, and what holds people there. |
| `roomSpace(d, c, room)` | how the space of a room from a hull part was worked out, and how far from the hull people stop; null for any other room. |
| `platformHeight(d, c, room)` | how high a platform's gravity goes, and whether it can be chosen there (setRoom's gravityHeight). |
| `wholeFloor(d, c, room, at)` | the outline of a floor from wall to wall of a room at the height of `at`, a closed ring in the ship; null where the room has none there. |
| `firingPoint(d, c, station)` | where a fire control station or console fires from. |
| `voidTroubles(d, c, part, faces)` | what would be wrong with hidden part `part` if it had these faces, as a drag has them, each with the faces to mark. |
| `roomContents(d, c, room)` | the parts that move with a room, each with the rule that says so. |
| `paintLost(d, c, room, surfaces, innerWalls)` | the painted surfaces a room would lose with these set to 'none', by name, and with innerWalls false the paint on walls copied from its hull part. |
| `roomPlaced(d, c, room)` | how a room sits in the ship: corners outside the hull, its least height, rooms it overlaps, and its edges. |
| `snapPoints(d, c, near)` | what a room dragged within `near` can snap to: rooms, their floors, and the hull. |
| `contactOn(d, c, ids, on, opts)` | where placeOn would put these parts. |
| `planFollow(d, c, moves)` | what follows when these rooms move, each by its matrix: the corridors that stretch, the links that become gaps, and those that close again. |
| `savedRooms(d, c)` | the saved rooms of a prop library. |
| `roomCopies(d, c)` | the placed copies of saved rooms that still follow their library, with what each has of its own. |
| `roomCost(d, c, room)` | what a room takes of the ship's memory, and how often the game draws what stands in it. |
| `roomCosts(d, c)` | every room's cost, and last the rest of the ship (`room` null). |
| `gameLoad(d, c, of)` | what the ship or a room ({ room }) costs the game, as counts and as shares of what it can take. |
| `fitWalked(d, parts, opts)` | a walked space fitted to a modeled room, which is its Room and Mesh parts `parts`. |
| `keepFit(d, parts, opts, fit)` | keeps a fit made in another thread, so that the edit that asks for it finds it done. |
| `roomFloors(d, c)` | the heights the floors of the ship's rooms are at, the lowest first, with the rooms on each. |
| `findWay(d, c, link)` | a way round what blocks the corridor of a gap, or null when there is none. findAnotherWay lays it. |
| `wallsAt(d, c, at, outline)` | the walls an opening here would go through, from the first room outward, and whether each can be cut. |
| `useFrame(type, at, ahead, up)` | the frame addUse takes for a part of `type` at `at`; `ahead` and `up` are unit vectors square to each other. |
| `entranceDrop(d, at)` | how far an entrance is over the ground when the ship has landed, and what stands in the way down. |
| `bayFit(d, c, room, craft, opts)` | whether a ship, a box or a vehicle fits a bay, at rest and on the way in: by the game's rule, which follows its pivot, and by Drydock's, which follows its whole hull. |
| `roomUses(d, c, room)` | what a room does in the game: its stations, screens, seats, berths and the like, each with what is wrong with it. |
| `solidityOf(d, c, part)` | how an object meets people now, as setSolid set it. |
| `overboard(d, c, room)` | the places of a room where people leave the ship, each with the state it happens in, landed or flying. |
| `crewSegments(d, c, room)` | how many path segments a room would add if crew used it. |
| `pathScore(d, c, state)` | how good the ship's crew paths are, over the trips from its berths to its stations. |
| `routeInShip(d, c, from, to, state)` | the crew's way on foot from one point to another, the way with lifts, and which the game would take. |
| `crewReach(d)` | every berth of crew, officers and troops, with the station whoever starts there takes, as the game gives them out, and how they get to it: from their berth, in a straight line, or by the crew paths. |
| `liftDependents(d, c)` | for each lift, the berths and stations that can't be reached without it. |
| `interiorProblems(d, c)` | what the checks of the interior find (INTERIOR_CHECKS). checkDesign has none of them, as it is given no companion. |
| `unanswered(d, c, problems)` | checkDesign's problems without those the rooms' record answers, such as a low ceiling in a crawlspace. |
| `problemCauses(d, c, problems)` | the problems as a person would tell them, a line a cause: how bad, which rooms, how far, what mends it, and where to work on it. |
| `dimFixes(d, c, room)` | the fixes a room has, then those it could have for its windows and seats while it is Dim, each with its cost. |
| `dimRoomNotes(d, c, rooms)` | what Dim light does to the windows and seats of these rooms, in words, with the way out. |
| `lightFaces(d, c, on)` | the faces a bake takes for lights when none are named. |

### pixels.ts

| Question | What it answers |
|---|---|
| `deltasOf(before, after)` | The changes from `before` to `after`, file by file in name order; tiles are compared as objects, never read. |
| `applyDeltas(p, d)` | `p` after the changes `d`: the tiles they don't name stay the same objects. |

### plain.ts

| Question | What it answers |
|---|---|
| `edit(op)` | An edit as data, without the trailing arguments left out (undefined, or null as JSON gives it). |
| `standsForEmpty(c)` | `c`, which stands for that one: it crosses as its handle, and whole while no module is there. |

### sheets.ts

| Question | What it answers |
|---|---|
| `LAYER_TEXT(fresh)` | `text` of addLayer (`fresh`) and of setLayer. |
| `LAYER_SCREEN(fresh)` | `screen` of addLayer (`fresh`) and of setLayer, which can take off what a display needn't have. |
| `shipOutline(d, view)` | the ship's outline seen from a side, as a schematic display takes it (`silhouette`). |
| `layerStamp(c, texture, layer)` | a hash of what a layer shows: its settings, its pixels, its recipe and the style and fonts that names. |
| `renderTexture(d, c, texture, opts)` | a texture's picture as a PNG. |
| `markSpot(d, c, mark)` | whether addMark would take `mark`, and where it would lie. |
| `flatAreas(d, c, mark)` | the faces of the hull where such a mark would fit somewhere, facing about its way. |
| `previewPanelLines(d, c, lines, opts)` | how lines would run over the hull, before addPanelLines builds them. |
| `fontFiles(c)` | the font files the design's texts and screen styles name, each once. |
| `trimOf(d, c, texture)` | a texture's strips and pieces, wherever they come from; null for one without. |
| `stripsOfFaces(d, c, faces)` | which strip or piece faces lie on, a list each. |
| `proposeTrim(d, c, texture, opts)` | strips and pieces for a finished picture, from the faces that show it, else from the picture. |
| `trimUse(d, c, texture)` | what each strip and piece of a texture is used for on the ship, and its faces one by one. |
| `stripRun(d, c, faces)` | the faces with the rest of the run each is in, across parts: on past every edge that a strip would run over, as far as the faces stay as high. |
| `tooTall(d, c, faces, texture, strip, opts)` | the faces that mapToStrip at true size refuses without `cut`. |
| `bestStrips(d, c, faces, texture, opts)` | what mapToBest with the same arguments does. |
| `placementOf(d, c, face)` | how one face lies on its texture, read from its UVs, so of a face laid by hand too. |

### turret.ts

| Question | What it answers |
|---|---|
| `turretDefaults(d, c, ids, gun)` | what makeTurret would make of parts `ids`. |
| `changedTurretPoints(points, change)` | `points` as setTurretPoints would leave them, the gun axis worked out. |
| `turretInfo(d, c, id)` | the points of turret `id`, its pieces, its gunner, and which way it points as drawn and once manned. |
| `turretPose(d, id, at)` | where the pieces of turret `id` are when it is turned and tilted so far (radians, 0 as drawn), and its muzzle. |
| `turretSweep(d, id, state, stepDeg)` | where turret `id` can shoot and what of its own ship is in the way, in cells of `stepDeg` degrees (0.5 to 45; 6 when left out). |
| `sweepPose(sweep, turn, tilt)` | the pose at the middle of a cell, for turretPose. |

## The core's modules, in their own words

### interior

| File | What it is |
|---|---|
| aboard.rs | Where people stop being aboard. |
| arrange.rs | Arranging what stands in a room (the I2 plan's Task 1): put on a surface, in a row or a ring, mirrored, lined up, spaced evenly. |
| barrier_floor.rs | The barrier laid in a slab between two stacked rooms that is too thin to stop the game's sight test. |
| bays.rs | Whether a ship or a vehicle fits a bay, by two rules side by side. |
| body_room.rs | A room whose seen space is a body: points, lines and areas, as a hull shaped with the tools of build/body keeps them. |
| canopy.rs | 3D canopy and freeform window creation: turns an existing Hull or Mesh part into a translucent Window part, ties it to a room's group, and keeps live healable boolean cutouts in intersecting closed Hull parts (and intersecting room surfaces, with rooms' inner … |
| canopy_follow.rs | A window that cuts a hull, the shape it cuts with and its hole go together. |
| cells.rs | Where a turning down is cut: a line's wedges, a curve's sections and wedges, a ball's cells, and the borders between them. |
| checks.rs | The interior's own checks: all Drydock's (never the game's), none blocks Finalize. |
| checks_curves.rs | Lane 2's check: a place in a turned room that no patch holds. |
| checks_furnished.rs | Notes on a furnished room: |
| checks_light.rs | The check about light: a floor that faces another way than the ship's up. |
| checks_links.rs | The checks of joints, lifts and hangars (checks.rs lists them). |
| checks_people.rs | The checks about people and what they ride in (checks.rs, lane 5): where they leave the ship, seats they can't arrive at, floors nobody meant, launchers, runways and parking. |
| checks_places.rs | Checks of where rooms stand to each other: walked spaces that share a place, floors that touch or nearly touch another room's walked space, and joints that came apart. |
| checks_shape.rs | Lane 1's checks: a room's walked parts, its edges, and what was changed by hand and no longer fits. |
| checks_ways.rs | Notes on where nobody gets to, and what is dark: |
| columns.rs | Floors first (look-ups §1.3): columns down through a model, the places people can stand, floors of few flat facets, raised into closed shells with upright sides and flat tops. |
| contact.rs | Where a thing goes when it is put on a surface: geometry alone, on points and triangles in the ship (the I2 plan's Task 1; the rules are Drydock's own, none is the game's). |
| contents.rs | What belongs to a room, and so moves with it. |
| copies.rs | The same room many times: copies with what is in them, which follow each other when they are linked. |
| copies_follow.rs | How linked copies of rooms (copies.rs) follow each other: after a step, what it did to one is done to the others as part of it. |
| corridors.rs | Corridors made and bent. |
| costs.rs | Every limit that exists only because of what the game does today, in one place, so that a fix in the game raises it here and nowhere else. |
| cuts.rs | The holes Drydock keeps in hulls and modeled walls, as one stack for each part. |
| dim_fixes.rs | What keeps a Dim room readable: its windows, and the people in its seats. |
| display_tags.rs | The parts of a ship that ask for a mod's display, by a tag in their group name. |
| edges.rs | The edges of a walked space, and whether anything holds people at them. |
| enclosed.rs | A closed space that several parts enclose, as the pieces of a room: the floors in it, straight up to where the ceiling comes down. read.rs `propose_room` asks for it where the faces over and under a place, drawn on, would leave the space. |
| entrances.rs | Ways into the ship: an entrance marked on the hull, then built with its door and its way down, and hangar doors that open from inside. |
| extent.rs | Where rooms and parts are in the ship, in boxes and corners: from the record alone where it has shapes, from the parts it names where it has a model. |
| filled.rs | The space people have in a closed hull part: all of its inside, moved in by the step the game stops people at. |
| fit.rs | A walked space fitted to a model of any shape: floors first. |
| floors.rs | The heights the floors of a ship's rooms are at: what the cut goes to, and what Page Up and Page Down go through. |
| follow.rs | What is joined follows: when rooms move, each corridor leaving them stretches by one hop, or stays and is marked as a gap. |
| given.rs | What the interior's edits take from a caller: a room by its key or by one of its parts, and the record's own shapes, read by the record's own readers (companion/rooms.rs), so an edit and a file say the same things in the same words. |
| gravity.rs | Down that turns within a room: the walked space cut into patches, each one walked part with a down of its own. |
| holes_follow.rs | The hole of a door, a window or a hallway goes with the wall it is in, whatever tool moved that. |
| inside.rs | A room inside another: the inner walked space, a hair larger, cut out of the outer one, never added as a second shell, since the game's inside test then fails twice (look-ups §1.5). |
| joint_floors.rs | Doors, openings and windows in the walls of a room whose floor gets another height. |
| keep.rs | What Drydock remembers of a link beside its record's fields: where its walls were cut, which parts of its own ride with it (a door at each stop), a lift's stops by name, how an entrance's way down is made. |
| keeps_to_part.rs | Rooms made from a hull part go with it when it is reshaped, cut up, joined to another or deleted, or when a hull part that reaches into their space changed. |
| kept.rs | Answers kept for a room's record, so a drag works out again only the rooms it touched. |
| leaf.rs | The door of a joint, a lift stop or an entrance: a leaf in the opening's own outline, moving as the door builder moves one (build/door_motion.rs), however the wall leans. |
| lent.rs | Palette slots lent to the default pictures of rooms (build/fresh_look.rs): those that show nothing but floors, ceilings and steps as Drydock made them. |
| lifts.rs | Lifts as links: a car, its walked space, and at each stop a door and its doorway. |
| light.rs | Light areas: some of a room's pieces with a group, a Room part and a walked part of their own, since a person takes the light of the walked part they stand in. |
| links.rs | Doors, openings and windows between rooms, and the one way any link's parts are made again. |
| load.rs | What a room or the ship costs the game to run. |
| looks.rs | What the user did to a room's plain surfaces, handed on when an edit gives the room other parts: rooms joined, a room cut in two, a light area with other pieces. |
| make.rs | Rooms made, shaped and set, and the one way a room's hidden parts are made again from its record. |
| mirrored.rs | Rooms mirrored whole. |
| moves.rs | Rooms moved, resized, split and merged. |
| open_ends.rs | Hallways that open into what they meet: no door, wall or frame between. |
| openings.rs | Holes in walls, and what goes through them: any outline, at any place and angle. |
| outer.rs | What goes through the hull stays with it: a window, an opening, a door or an entrance to the outside, with the shaft lofted to the skin and the glass or the door in it. |
| part_places.rs | Where each part is, for the names the app shows it by ("Hull, port, aft", "Door, Corridor"): the room it stands in or joins, and its place on the ship. |
| part_room.rs | Reassigning eligible parts to a room (or clearing to exterior): updates `.SoH` `header.group` via `canopy::resolve_room_group`, syncs `belongs.add` / `belongs.remove`, and cleanly detaches any managed room ownership link (such as an inner-wall lining `Mesh`). |
| passage.rs | The way through an opening: the void that joins two walked spaces, the hull void outside, and the crew's path, for a door of any outline facing any way. |
| patch_looks.rs | How the faces look that close a hole again. |
| path_plan.rs | The fewest joints and legs that serve one room: |
| paths.rs | Crew paths in few, long, straight legs: joints at the doors, then the fewest others where door lines and center lines cross, a greedy connected cover, then pruning (path_plan.rs). |
| place.rs | Figures beside a drag: where a room fits, what it snaps to, and what a preview shows. |
| plan.rs | The plan arrangement as the interior uses it: outlines seen from above in feet in, one map of points and faces out. |
| platforms.rs | Platforms: floors with a gravity of their own that stand in a room, whichever way that room's own down is, or in one where people float. |
| players.rs | Who a ship is for: how high the players' eyes are, as the game's character screen gives it. |
| raise.rs | Outlines with floors and ceilings raised once into closed shells. shape.rs calls it for walked spaces, surfaces.rs for what is seen, edges.rs for the sides. |
| read.rs | Ships made elsewhere: rooms read from their walked spaces, which are what the game itself counts as rooms, never guessed from walls. |
| rename.rs | The game's name of a room follows the name the user gives it. |
| rim.rs | The rim of an opening to space without a door: open, or on request with a barrier that keeps people from stepping off it and lets a ship in. |
| room_cost.rs | What each room costs of the ship's memory and drawing, by the game's own count of a part (checks/memory.rs). |
| room_hull.rs | How a room meets closed Hull parts (`atHull`: |
| room_light.rs | Bake room light: glow on the corners of a room's faces, which the game adds to its light (H_SunLight.glsl has the light, Sc.v.glsl the glow: render/lighting.rs `lit_channel`). |
| route.rs | A way for a corridor round what is in the way, seen from above: from one door to another, square to both. |
| routes.rs | Route tests through the ship: by walking and ladders first, then with the lifts crew ride. |
| runs.rs | A corridor's path and the shape along it. |
| save_room.rs | The edits of saved rooms: |
| saved_rooms.rs | Saved rooms: what a room of a prop library is, taken out of its records, and put into a ship as rooms of its own . |
| shape.rs | A room's shape from its record: outlines with floors and ceilings of any slope, joined in plan and raised once into closed shells. |
| shared_walls.rs | A wall that several rooms share moves in one step. |
| sides.rs | The sides of a room that gets another outline. |
| slabs.rs | What is between two walked spaces, measured square to their floors: the slab over one and under the other, or the place they share. |
| solid.rs | Closed solids of flat faces, as walked parts are made of: cut by a plane and closed again, their flat areas joined and cut anew into few faces, and given as a part's mesh. |
| solids.rs | Objects that stop people, and walls that block sight: both are barriers, and a barrier always blocks sight. |
| split.rs | Walked spaces of many faces cut into several, since the game takes 64 faces a part well and more badly. |
| stand.rs | Where people stand under gravity in a hull part whose sides lean (filled.rs, trim.rs): its floors as closed spaces that go straight up, and the height from which on the rest of the room's space may begin. |
| steps.rs | Ladders, stairs and slopes between two floors, of two rooms or of one. |
| surfaces.rs | A room's plain floor, walls and ceiling: one Room part for them all, each surface known by its key, so one wall painted or pushed out by hand leaves the others Drydock's. |
| theirs.rs | Doors of a ship that was made without Drydock, kept track of with the rooms they join (read.rs `adopt_joints`). |
| trim.rs | Where people can be in a room that is trimmed to the hull (room_hull.rs `RoomHull::Trim`): its walked space cut to the hull parts it crosses, each moved in by how far people stay from a hull (costs.rs `hull_inset_ft`, or the room's own number). |
| twins.rs | Twins: two rooms across the ship's middle that follow each other, whoever changes one of them and by whatever edit. |
| uses.rs | What a room does for the game: stations, seats, berths, pads, bays. |
| void_rules.rs | What is wrong with a walked space, a hull void or a barrier while the user shapes it by hand. |
| walker.rs | How the game's crew walk a route: when they run, when a joint counts as reached, and when they have arrived. |
| winding.rs | The winding number of many triangles round a place, by a tree of them: the fast winding number of Barill, Dickson, Schmidt, Levin and Jacobson, "Fast Winding Numbers for Soups and Clouds" (2018). |
| window_reveal.rs | The narrow faces round a window that opens a hull and the inner walls set in from it: they close the space between the two skins, so that nobody looks in between them. |
| work.rs | One edit of the interior while it runs: the design and the companion side by side, each step seeing the one before it. |
| working_place.rs | A whole working place in one act: |
| wrap_hull.rs | Hull-wrap generator: builds a closed, editable `Drawing::Form` Hull part that wraps all (or selected) rooms in a design with outward wall clearance, tapered nose/tail caps, and rounded chines. |

### build/hull

| File | What it is |
|---|---|
| arc.rs | The round section the bevel's strip and the fillet's strip are built from (build/hull/arc.ts): a cubic Bezier from one point to another, leaving and arriving along given directions, with the handle length that makes it the circular arc of that chord and turn … |
| arrange.rs | The second part of the solid cut: every triangle the meeting line touches is cut along it in its own plane, the meeting line is traced into closed seams, and the pieces and untouched faces are flooded into regions for the boolean to keep or drop one region at … |
| array.rs | Arrays (build/hull/array.ts): copies of faces along a line (`shapes::array`) or round an axis (radial_array), and the copies of a part that arrayPart makes. |
| bevel.rs | Bevel on a finished mesh: a round or flat strip in place of each picked edge, every edge and corner made in one way. |
| bodies.rs | What stands on a drawn form goes along with it: plates, blocks and rows of ribs, each closed body by itself. |
| boolean.rs | The difference, intersection or union of two closed solids (build/hull/boolean.ts): contacts, then arrange, then each region of the cut surface kept or dropped by where it lies in the other solid, then the repair of what the cut left thin, then the checks. |
| both_sides.rs | Parts on both sides of the ship: a Hull or Mesh part with a linked copy that is its mirror image across the ship's middle, and what stands on it there too. |
| bridge.rs | Bridge (build/hull/bridge.ts): a tube between two ends, each a region of faces (removed) or an opening. |
| conform.rs | Conforming a part's faces onto a target surface: projects picked faces (or the whole part) onto another part's surface with an optional offset, thickness, projection direction, and maximum projection distance. |
| contacts.rs | Where two closed solids meet, the first part of the solid cut (build/hull/contacts.ts). |
| correct_uv.rs | Correct UVs for a move of some points (moveElements with uv: |
| cut_opens.rs | Whether a cut opens a side of the part it probably wasn't meant to: a recess wider than the side it is cut in where a corner of that side is trimmed off, or so deep that its floor comes out at the back. |
| cut_told.rs | What a cut did, in a sentence: that it goes through, or how deep it stops and how much is left behind it. |
| decimate.rs | Decimation: fewer triangles for nearly the same shape, by half-edge collapse. |
| deform.rs | Deformers for a whole part over a range along an axis: taper, twist and bend. |
| delete.rs | Faces of a mesh taken out by points, edges or faces (build/hull/delete.ts). |
| dissolve.rs | Points, edges or faces of a mesh dissolved: the faces round them join into regions, each triangulated again from its outline (build/hull/dissolve.ts). |
| edits.rs | The hull tools as edits (build/hull/edits.ts): each finds its part, runs its tool on the part's faces, holds the result to the most triangles a design may have, and says in notes what it did. |
| elements.rs | Points, edges and faces of one part for the page's edit mode (build/hull/elements.ts): finding the ones a caller names, the welded view they are numbered in, and the edge and face loops of Blender's rule. |
| extrude_edges.rs | Edges of a mesh extruded by an offset, a new face from each (build/hull/extrude-edges.ts). |
| faces.rs | The faces of a mesh as the user has them: one stored face, or several in a group, each with its outline and its holes (FACES.md). |
| falloff.rs | Proportional editing: how far every point of a part is from the points picked, and how much of a move it takes for that (DETAIL.md, "Proportional editing"). |
| fillet.rs | The fillet's third part (plan, "The fillet (Tasks 21-24)"): the blend strip. fillet_trim (fillet_trim.rs) leaves the union of two shells open along two trim loops per join, with stations along each. |
| fillet_trim.rs | The fillet's second part (plan, "The fillet (Tasks 21-24)"): the trim lines. |
| fold.rs | When a face is flat, and how it folds when an edit moves a corner off its plane (FACES.md, "Flat, and folding"). |
| form_edge.rs | Where the rounded edge of a form lies. |
| form_ways.rs | The way from one drawing of a form to the next: where each place of the old skin is on the new one, and which old face a new one is, or is a part of. forms.rs tells the first to what follows a hull, and takes the paint over by the second. |
| forms.rs | Forms: |
| frames.rs | The planes a loft's sections stand on (build/hull/frames.ts): square frames along an axis or a path, the checks that they don't cross, and a smooth curve through points. |
| hints.rs | A hint of a value that builds, found by trying (build/hull/hints.ts). |
| inset.rs | Faces inset by an even border (build/hull/inset.ts): each point of the region's edge gets a new point at its mitre, taken onto the region's own triangles, and a ring face joins each edge to its new copy. |
| join.rs | Join and Separate for Hull and Mesh parts, as Blender's Join (Ctrl+J, into the active object, which keeps its data and settings) and Separate (P: |
| join_faces.rs | Join Faces and Join Flat Faces: stored faces become one face, and nothing of the game's part changes (FACES.md, "Where a face ends"). |
| kernel.rs | What the hull tools share (build/hull/kernel.ts): corners taken apart and mixed, faces made from polygons and back from a welded mesh, closed solids, and how segments and triangles meet. |
| knife.rs | The knife: lines cut into the faces of a part, as seen from where the user looks (DETAIL.md, "Knife"). |
| live_plane.rs | Where live symmetry puts a part's plane when it is turned on, and which half it keeps (build/hull/live-plane.ts). |
| loft.rs | The section loft (build/hull/loft.ts): a closed solid through 2D sections placed along a world axis, on given frames, or along a path on twist-free mitred frames, capped at either end or both, with simple UVs that run round each section and along the loft. |
| loft_jumps.rs | What a loft tells of a point that jumps: one that moves far sideways between two sections close together, which leaves a spike or a fold in the skin. |
| loft_round.rs | A loft's end rounded by a radius: the sections that make the rounding, put in before the loft is made, so that all that follows (the loft, the drawing it keeps, its cuts) sees plain sections. |
| loop_cut.rs | Loops cut round a ring of four-sided faces (build/hull/loop-cut.ts), and the ring's walk, which the face loop of the selection takes too. |
| lying.rs | What lies on a part's skin, for a cut that has a choice where the skin under it goes: a straight seam (boolean.rs `leave_out_diagonals`) lets the skin beside it move by as much as a bent side bends. |
| merge.rs | Points of a mesh merged: those named, or every two closer than a distance (build/hull/merge.ts). |
| merge_flat.rs | The flat-face merge (build/hull/merge-flat.ts): faces joined edge to edge that lie in one plane, look the same and share one texture map are a region; the points inside it that only it uses are dropped, and it is triangulated again from what is left. |
| mirror.rs | Points, directions and moves across a mirror plane, and values found by where they are (build/hull/mirror.ts). |
| move_elements.rs | The edit-mode move: points, edges or faces of one Hull or Mesh part moved by an affine transform, as Blender's edit-mode Grab, Rotate and Resize move the selection's vertices. |
| on_edges.rs | Corners that lie on a loose edge of a neighbor without being joined to it, as another program or an older cut leaves them: the surface is closed there only for as long as the corner stays on the edge. |
| overlay_follow.rs | Overlays follow their hull (build/hull/overlay-follow.ts): when an edit moves or remakes a hull's points, the overlay parts lying over it (panel lines, a Decal part, any part marked as an overlay) move with it, each corner to the same spot on the same … |
| plate_patch.rs | Surface plates, part 1 (build/hull/plate-patch.ts): where a plate sits on its host. |
| plates.rs | Surface plates, part 2 (build/hull/plates.ts): a plate as a closed shell of its own on its host's skin. plate_patch.rs gives where the plate sits (the skin under its outline and under its inset top, and the two rings with one list of params); here they become … |
| profiles.rs | Section profiles for the hull tools (build/hull/profiles.ts): closed 2D outlines (rounded rectangles, chamfered shapes, splines, mirrored halves), the operations a loft needs on them (resample to a point count, blend two, offset in or out) and a bend report … |
| push_pull.rs | A region of faces pushed or pulled (build/hull/push-pull.ts): the region moves, a wall grows from each edge round it, and where the move lies in the plane of the face beside an edge that face slides or stretches instead. |
| quads.rs | Which triangles of a welded mesh make four-sided faces (build/hull/quads.ts), and the refusal of an edge with more than two faces: anywhere in the mesh, or near the faces a tool changes. |
| recut.rs | One face cut into triangles again for a new outline, its picture staying where it was (FACES.md, "Cut again"). |
| refusal.rs | The refusals of the hull tools that another tool catches to do something about them (the classes over Error and SohError of build/hull: |
| regions.rs | The flat regions of a welded mesh, and one region cut into triangles again (build/hull/regions.ts): over its own outline alone, or with points added where a triangle would be thin. |
| rim.rs | 2D polygon-with-holes earcut triangulation, inward mitered offset, and containment/clearance checks for multi-hole Lofts. |
| rings.rs | A form's faces from rings of places: what a loft along an axis, on frames or along a path (loft.rs) can't take. |
| select.rs | How a caller names edges and faces of one part (build/hull/select.ts), and finding them in its welded mesh. |
| shade.rs | Smoothing by hand: |
| shell.rs | Shell (build/hull/shell.ts): an open surface given an even thickness. |
| similar.rs | Faces alike by their paint, their palette slot or every setting (build/hull/similar.ts), and which slots a part uses. |
| slice.rs | A mesh sliced by a plane: corners within SNAP_FT of the plane are moved onto it, every face the plane crosses is cut, and a trim then drops one side and caps what the cut left open. |
| slide.rs | Slide: points run along an edge, and edges along the faces beside them, each point on a rail of its own (DETAIL.md, "Slide"). |
| steps.rs | What was done to a drawn form after it was drawn, played again when its sections change: cutPart, slicePart, and addPlates into the form itself. |
| subdivide.rs | Subdivision of a finished mesh: |
| surface_walk.rs | Walking on a mesh surface and imprinting loops on it: the fillet's first part. |
| symmetry.rs | Symmetry: a part rebuilt from one half, or the mirror image of a part as a twin. |
| thin.rs | Which thin triangles are at fault. |
| to_form.rs | Converts an Added primitive (`BodyDrawing.primitive`) or a compatible single-loop mesh/Body into an editable sectioned `FormDrawing`. |
| twisted.rs | A twisted face between two edges in space, as a solid: the shape 'twisted', to build with and to cut with. |
| wear.rs | What old triangles wear, read by their places for new ones: paint and texture a triangle, and a place in the picture, an effect and a glow a corner. |
| welded_view.rs | A mesh as the hull tools and the page's edit mode take it apart (build/hull/welded-view.ts), kept with the mesh, so a row of questions about one mesh welds it once. |

### build/body

| File | What it is |
|---|---|
| carve.rs | Areas parted along lines over them: what the loop cut and the knife end in (tools_cut.rs). |
| cubic.rs | What the tools do with a line's cubic beyond curve.rs, which has places on it, its ways and its cut: a part of it, the one that fits some places best, the place nearest to a point, its length and its handles. |
| curve.rs | The curve of a line: a cubic through its two points. |
| cutters.rs | Cuts that stay open: a cut made with a part that has a net keeps that net in its step (companion/body.rs `BodyStep::cutter`), so the well in a hull can be moved and reshaped later. build/hull/steps.rs keeps the steps and plays them again; what is a body's … |
| draft.rs | A body while a tool changes it: new points, lines and areas get their ids here, and what goes is told of. |
| drape.rs | Panel lines and lettering on a body whose skin was bent under them (make.rs `remade`). |
| folds.rs | Where an area with a straight rim folds when its points leave its plane: along straight lines between its own points, as a face of a plain part does (hull/fold.rs). |
| from_mesh.rs | A net for a part that has none, from its faces: a face the user sees is an area, a line is soft where the part is lit smooth across it, and all lines are straight. |
| in_room.rs | What interior/body_room.rs needs of a net that is a room's: made of a drawn room's faces, its skin with the cuts in it, and where a place on its walls went when a tool changed it. |
| lies.rs | Where a place lies on some faces: the triangle of them that is nearest to it. make.rs asks it which area a stored face is of and where a place on the old skin was, cutters.rs which cutter a wall was cut by. |
| looks.rs | What the faces of a body wear when they are made again: the paint and the texture of the area each is on, or was a piece of (make.rs `remade`). |
| make.rs | Bodies made, picked on and changed in place, with what stands on them (the pattern is build/hull/forms.rs, which does it for forms). |
| net.rs | A body's points, lines and areas with their neighbors, for reading (`Net`), and what everything built on it goes by: where a line runs on, what a side of an area is, which areas a ring crosses, what lies on the other side of a body that is kept alike, and the … |
| patch.rs | The patch of a four-sided area: bicubic, its rim the curves of its four sides (curve.rs). |
| print.rs | The print of a part's faces: a few numbers that say which faces they are, and nothing of the rules that made them. |
| shapes.rs | The shapes of Add as nets: box 8 points, wedge 6, cylinder two rings of 4, cone a ring of 4 and a tip, sphere 8, capsule four rings of 4, torus 4 rings of 4. |
| skin.rs | The faces the game gets for a body: its areas divided as finely as their lines bend, with the normals of the true curve. |
| surface.rs | What the tools ask of an area's true surface beyond a place on it (`skin::Surface`): the place nearest to a point, and the inner points that let a new area lie on an old one. |
| tools.rs | The one way from an edit to a tool on a net. |
| tools_build.rs | Building out of a net: areas pulled out or pushed in, rims inside an area, strips along a line, and a tube between two rims. |
| tools_cut.rs | Cutting on a net: rings, knife lines, and lines taken out again. |
| tools_move.rs | Moving on a net: points turned, moved and resized, slid along their lines, merged, deleted, and edges drawn out. |
| view.rs | What the page draws of a body and picks on, packed, and what the column says of a pick. |
| ways.rs | What points, lines and areas are, set by the user: |
| went.rs | What a tool made of a body, and what became of its areas: so that paint, texture, panel lines, plates and pins find their place on the new skin (make.rs `remade`). |

### build

| File | What it is |
|---|---|
| barriers.rs | Barrier boxes: invisible boxes people can't walk through, for furniture, railings and the sides of stair ramps in rooms whose look comes from kit pieces (Mesh parts, which never block). |
| belongs.rs | What Drydock knows to belong to a part, so that a click takes them together: a hull's panel lines, and the set of a station, console or turret (build/station_sets.rs). |
| carry_stacks.rs | A library's sheets with their layers: recipes, colors, own styles, and the marks and panel lines of the parts that came. pictures.rs brings the pictures onto the palette; here the textures that hold a sheet's picture become that sheet, painted in the same … |
| cdt.rs | A triangulation of points in a plane that has given segments as edges (build/cdt.ts): |
| clean.rs | Cleaning the geometry Drydock makes, before it reaches a design: degenerate triangles dropped, bent quads split, corner normals turned to the side their face faces. |
| clearances.rs | The clearances and default sizes the builders use, in one table, each with where it comes from (build/clearances.ts). |
| companion_rules.rs | The companion file's rules that need the design read as station sets and crew spots (build/companion-rules.ts): which of its entries are stale, all kinds together (what dropStaleEntries removes), and where a saved probe's end is. |
| crew_spots.rs | Where the game puts people (build/crew-spots.ts): a station's operator, a console's seated user, a turret's gunner, a berth's sleeper, a post's occupant, a medic's patient. |
| decal_edits.rs | Pictures laid as decals, and what the hull shows copied onto one (job 3): the edits placeDecal and copyToDecal, brought by build/marks.rs. |
| door_builder.rs | A door made of leaf parts, or a door's motion made again (build/door-builder.ts): its eleven states, its doorway and hull voids, its walk path and switches, and the record the companion keeps of it. |
| door_motion.rs | How a door moves (build/door-motion.ts): its eleven state meshes from one motion (a slide, a swing or a split), whether a motion fits the leaves, and the motion a new door gets. |
| doors.rs | A door between two rooms, or between a room and the hull (build/doors.ts): the opening cut in both walls, the slab that fills it with its motion, the lining, the doorway and hull voids, the walk path and the switches, as one step. |
| doorway.rs | What a door stands between (build/doorway.ts): the room voids or the hull on its two sides, the doorway and hull voids and the walk path that join them, and where its switches go. |
| finalize.rs | The finalize pass, on a copy (build/finalize.ts): the off-grid offset (offset_search.rs), the measured hull volume stored and the gain put into the framework by the game designer's rule (checks/volumes.rs fit_to_hull), then the whole check with the exact … |
| firing_point.rs | Where a bay fires from: the place in the ship that a fire control station or console keeps (m_EmitLoc). |
| fit.rs | Whether a design's rooms fit inside its hull (build/fit.ts): each room's corners against the hull's skin, its headroom and its doors against the builders' clearances, and the scale that would clear every shortfall. |
| fresh_look.rs | What a new part looks like before anybody has textured it: the same feet a tile on every face, upright, and a picture made for its place. |
| gear_builder.rs | Landing gear made from parts, and changed later (build/GEAR.md, "The edits"): its pieces and their moves, its states made from the landed mesh, its pieces taken out and put back, and the leg on the other side. |
| hinge_line.rs | The line something turns about, found on a shape: along an edge, through two points, or through the middle of a round loop. |
| kit.rs | Kit pieces (build/kit.ts): groups of parts in a library design, copied into rooms, and the palette slots copied faces need, which pastes and props carry the same way. |
| lens.rs | Parts made into Light, Nav, Beacon or Strobe lenses (job 3), as the game's designer makes them: |
| lifts.rs | Lifts (build/lifts.ts): a car and the room void that rides with it, and the stops they stand at. |
| mark_fit.rs | Where a mark fits on the hull (job 3): the one rule behind the preview, Show room and the edits of build/marks.rs. |
| mark_mesh.rs | The faces of marks, decals and copies of the hull (job 3): pieces of a surface lifted off it. |
| marks.rs | Lettering and pictures on the hull (job 3). |
| mirror_twin.rs | A part's copy on the other side whose pictures read right. |
| new_part.rs | A new part of any type, correct by default: the part reference (knowledge/parts.rs) says how the type is placed, the fresh part (knowledge/fresh_part.rs) holds the game constructor's values, and this puts the given geometry in: faces for face parts and state … |
| offset_search.rs | The off-grid offset of the finalize pass (build/offset-search.ts): the move, under a metre on each axis, that gives the hulls the most of the game's whole-metre grid corners. |
| panel_lines.rs | Panel lines on the hull: thin strips laid on the skin from a network of points, all in one Decal part, every strip showing one bar (white ink on clear, 1-bit) in the network's color and opacity. |
| part_convert.rs | Interchangeable part types: |
| part_modules.rs | The module a station, console or turret holds, what else fits it, and swapping it (build/part-modules.ts). |
| paste.rs | Copy and paste of parts: a clip is a design holding the copied parts with the design's header (so its palette), and a paste copies a clip's parts into the open design, moved by a matrix, in one undoable step. |
| path_frames.rs | Flat paths of straight and curved stretches, and a frame's axes (from build/deck-frames.ts): what a corridor's legs, a down toward a curve and the drawings of rooms are worked out with. |
| paths.rs | Walk paths made for a whole design (build/paths.ts): one joined network at path height, grown room by room from the paths there are, so that every spot of every room sees a node of it, every operator, berth and post has one, and it goes through every door … |
| pictures.rs | The pictures of parts that come from another design (a prop, a saved room, a kit piece, a paste): they go onto shared sheets of the palette in the same step, and none comes twice. |
| pieces_motion.rs | Pieces of a mesh that move on hinges and slides, some riding on others (build/GEAR.md, "The motion"). |
| place_props.rs | Placing props from a prop library (build/place-props.ts): the copies, their rooms, slots, ties and door records, and the prop as a design last read it, compared with the library's now. |
| project_uv.rs | The game's texture projections on whole parts (build/project-uv.ts): each part's faces, or one state's, with new UVs. |
| prop_overrides.rs | Local changes to placed props (build/prop-overrides.ts): each placed part compared with its library part as placed, Revert Overrides and Duplicate Linked. |
| prop_part_types.rs | Which part types a prop may hold and what each does in it (build/prop-part-types.ts), and the parts a set of picked parts makes a prop of. |
| prop_status.rs | Where each placed prop stands against its library, and a library's props' fingerprints (build/prop-status.ts). |
| prop_update.rs | Update Props (build/prop-update.ts): the placed props of a design brought up to their library, local changes kept. |
| ramp.rs | Boarding ramps (build/ramp.ts): the parts that make a hull door's open stair a ramp the game boards, measured on the design with the game's own collision rules, and the crew path down it. |
| repairs.rs | Repairs named after the checks' problems (build/repairs.ts): each takes a problem check_design reported and gives the one undoable edit that fixes it. checks/catalogue.rs's `repair_for` maps each problem id to its repair id (the checks don't call into build); … |
| room_at.rs | Which room a point of the ship is in (build/room-at.ts), a doorway's point being in the room on its side of the leaf. |
| room_owned.rs | Which parts and surfaces of a room or link are still Drydock's, as it wrote them, and which the user changed (build/room-owned.ts); and the rebuild that replaces the first and leaves the second alone. |
| rooms.rs | Rooms built as a movie set (build/rooms.ts): a Room part with inner faces only, its visible walls, floor and ceiling seen from inside, and a RoomVoid set in from its walls, the space people walk in, both under the room's group name. |
| scale.rs | Scaling a whole ship: its parts and the volume allocations that go with them, in one undoable step. |
| screen_plate.rs | A thin plate with a drawn screen on its front (build/screen-plate.ts), cut to the screen's outline. |
| shape_args.rs | Faces given as shapes, `{ shapes: [{ shape, args }, ...] }`, for a caller with only JSON: each builder's arguments read from plain data and the faces built (api/index.ts editFaces). |
| shapes.rs | Primitive and shape builders: closed solids in the game's winding, for hulls and for the voids and rooms later built from them. |
| smooth_parts.rs | Smoothing and flattening the stored corner normals of existing parts: the game designer's Smooth and Flatten, applied to whole parts. |
| station_pads.rs | The pads of a transporter station: how many there are and where. |
| station_sets.rs | Which parts go with a station, console or turret when it is moved (build/station-sets.ts): only explicit companion `stationSets` entries (`add` / `remove`). |
| systems_edits.rs | The Systems workspace's edits (build/systems-edits.ts): the volumes, set by the game designer's rule (checks/volumes.rs), and the six modules a spacecraft holds in its properties; and what each save settles, the measured hull volume. |
| ties.rs | What becomes of the part references a copied part stores (build/ties.ts), one rule for every tool that copies parts. |
| tiles_kept.rs | A resize keeps the size of the default tiles: a face that still wears the look a new part has (build/fresh_look.rs), at exactly that size, is laid anew when an edit stretches it, so its picture goes on instead of being stretched. |
| turret_builder.rs | Turrets made from parts, and changed later (build/TURRET.md): the points they turn about and fire from, their gunner's place and screen, their base and gun taken out and put in, and the frames the game never shows. |
| turret_pieces.rs | Moving one piece of a turret (build/turret-pieces.ts): its base, its gun, the gunner screen or the gunner's place, the last two with the parts of the turret's set that go with them. |
| windows.rs | Windows (build/windows.ts): an opening cut through a hull and a room's wall, and the Mesh walls between them that are named; the hole lined; and glass at the skin, as the designer's Window Jig makes them (AuScParts::JigCutParts, OpenShoresMain@5972fc2 … |
| with_lines.rs | Picked parts taken together with their panel lines and decals, to be made into another part: each part's own faces, and after them those of the lines that lie on it (build/belongs.rs). |
