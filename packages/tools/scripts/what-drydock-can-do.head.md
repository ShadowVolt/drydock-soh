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
