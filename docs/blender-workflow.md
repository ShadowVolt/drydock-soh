# Blender workflow

Drydock can shape a hull itself, and that is the default route: its hull tools (lofts from sections, cuts, slices,
bevels, fillets, live symmetry and the rest; see [Hull tools](library.md#hull-tools)) build the hull in
the design, and the guided session's hull form step uses them. Blender stays an option for anyone who would rather
model there. This guide covers that route and bringing its result into Drydock. Scale, anchors and fitting to
reference drawings (sections 2, 3 and 8) apply on either route.

This guide takes a hull from an empty Blender scene into a Shores of Hazeron design: scene set-up, modeling for what
the game can draw, export, import into Drydock, scoring the shape against reference drawings, and loading it in the
game. It needs only plain Blender (checked with Blender 5.3) and this repository, set up as in the
[Build and change Drydock](development.md#build-and-start-the-app).

On this route Blender makes the outer shape. Drydock does what is particular to the game: Hull and Mesh parts, rooms, voids, doors,
landing gear, systems and the checks.

Every `soh` command here runs from `packages/tools`. The examples keep their files in `packages/tools/out/ship/`, which
git ignores; any folder works. They use the example ship from section 5, exported as in section 6 and imported as in
section 7. Sections 3 and 4 show import options on your own export; with the example, run them after section 6.

```bash
cd packages/tools
```

## 1. Set up the scene

- **Units.** In Scene Properties, Units: Unit System **Metric**, Unit Scale **1.000**, Length **Meters**. glTF files are
  in meters, and `soh import` reads them as meters unless told otherwise.
- **Axes.** Keep Blender's Z up and point the ship's nose along **+Y**, with starboard along +X. After export with
  +Y Up and `soh import` (whose `--up y` is the default), the axes come through unchanged:

  | Blender | Drydock and the game |
  |---|---|
  | +X | +x, starboard |
  | +Y, the nose | +y, forward |
  | +Z | +z, up |

  The export turns Blender's Z-up into glTF's Y-up, and the import turns it back by a rotation, never a mirror. Blender's Front view (numpad 1) looks along +Y, so with the
  nose on +Y it shows the stern; the Back view (Ctrl + numpad 1) shows the nose.
- **Origin.** Keep the world origin inside the hull. The game takes the origin as the ship's center of gravity.
  Finalize compares it with the hull's extents on each axis, the box round all the Hull parts, and stops with "CG
  outside design extents" when the origin is outside that box (`OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:665-742` in the game
  source; the box is taken at `OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:1986`). Inside the box is all Finalize asks, but an
  origin inside the hull itself is the safe choice.

## 2. Place the anchors

Before refining the outside, place the spaces the ship has to have where the reference drawings put them: the entry
hatches, any bay a smaller craft lands in, and the cockpit, as plain boxes. Shape the hull around them. A hull fitted
only to its outline drawings can end up with a curve, a fairing or a nacelle mount across its own door. What the game
asks of a hatch sill is in section 4.

Keep the anchors in a collection of their own, shown as wireframes (Object Properties, Viewport Display, Display As
**Wire**) and switched off for renders (Object Properties, Visibility, **Renders** off). The export in section 6 is
limited to renderable objects, so they stay out of the file.

Check them in Drydock after each import (section 7). Note each anchor's corners (the build script in section 5 keeps
them written down), turn them into the design's feet with the same factor as `--units`, and test those points against
the imported hull: no Hull part should cross a hatch opening, the cockpit or a bay's way in.

## 3. Choose the scale

A ship's published dimensions set its **proportions**. Its size in the game is your choice, made for how it plays:

- Rooms of about 3 m (a room void 2.8 m high) are the community's guidance (from the OpenShores wiki). A ship drawn for film or
  TV can come out smaller than that at its published size. Low headroom is a note in the checks, not an error, so a
  little under is fine where it helps the shape.
- Choose **one uniform factor** for the whole ship and keep it. Stretching one axis to fit a room changes the shape
  you were matching.
- Score the fit (section 8) at the chosen size: multiply each stated dimension by the factor.

You can scale in Blender, or model at the stated size and scale on import: `--units` takes the feet per Blender unit,
so a factor of 1.25 is `3.28084 × 1.25 = 4.101`. With your own export in place of `ship.glb` (for the example ship,
after section 6):

```bash
npm run soh -- import out/ship/ship.glb --out out/ship/ship-125.SoH --split --units 4.101
```

## 4. Modeling rules

### Triangle budget

A ship's blueprint must stay under the game's memory limit of 120,000,000 bytes. A flat triangle face costs 171
bytes, and one whose corners keep their own normals for smooth shading up to 243, so about 490,000 to 700,000
imported triangles fill a ship with nothing else in it. Each 1,000
triangles take 0.14 to 0.2 % of the limit. The interior, textures and fittings come out of the same budget, so keep
the hull well under it.

- Each Blender quad becomes two triangles, and an n-sided face n − 2. This is also true when the face stays whole.
- A **Mirror** modifier doubles what you model.
- A **Subdivision Surface** modifier multiplies the faces by 4 at each level: a 500-quad cage is 8,000 quads at
  level 2, which is 16,000 triangles, about 2 to 3 % of the limit (171 to 243 bytes each as triangle faces). Use the lowest level that reads smooth, and keep large
  flat areas out of it.
- `soh import` prints the triangles and the share of the limit before it writes anything. An import that takes the
  design past what the game accepts (101 %) is still written, with a warning that Finalize will refuse the design
  until it comes down.

### Modifiers and tools

Mirror, Subdivision Surface, Bevel, Solidify, Boolean and curves swept with a bevel profile are all fine: the export
applies the modifiers and converts curves to mesh. Two cautions:

- **Booleans** leave long, thin triangles and stray vertices along the cut. Apply the boolean, then tidy the cut
  (Mesh, Clean Up, Merge by Distance and Limited Dissolve) before you go on.
- **Solidify** gives a plate a back face. Without it, a single sheet is invisible from one side (next point).

### Face direction

The game draws only the front of each face. Turn
on **Face Orientation** in the Viewport Overlays: blue is the outside, red is the inside, and nothing on the outside
of the ship should show red. Mesh, Normals, **Recalculate Outside** (Shift + N) fixes a closed piece. Turn on
**Backface Culling** in the Viewport Shading options to see the ship as the game will draw it.

`soh import` keeps the file's winding and only turns faces that disagree with the rest of their piece, which it
reports as "turned round". Use `--winding file` for pieces you've wound exactly as you want, like interior kit pieces
seen from one side: every face then keeps the winding you gave it.

### Apply the scale

Apply each object's scale before you add modifiers (Object, Apply, **Scale**, or Ctrl + A). Bevel widths and Solidify
thickness are measured in the object's own units, so an object scaled unevenly gets uneven chamfers and walls.

### Hard edges

Drydock ignores the normals and the smooth or flat shading in the file and works out its own on import: where two
faces meet at more than **40°**, the edge stays hard; gentler bends are shaded smooth. So:

- A round shape needs at least 10 segments around (36° a step) to shade round. A 16-sided tube is smooth.
- Make a hard edge with real geometry. A 90° corner left sharp stays hard. A one-segment Bevel turns it into a 45°
  chamfer whose two edges both stay hard. A Bevel of 3 or more segments makes steps of 30° or less, which shade as a
  rounded edge.
- Blender's sharp-edge marks, auto smooth and custom normals don't reach the game. If you want a different angle for
  the whole import, `soh import` takes `--crease <degrees>` (again on your own export, or the example's after
  section 6):

```bash
npm run soh -- import out/ship/ship.glb --out out/ship/ship-crease30.SoH --split --crease 30
```

### Slivers and T-junctions

`soh check --shape` reports faces under 0.01 ft (3 mm) across and under a tenth of their length, and hull corners that
sit on another face's edge without being joined to it, called T-junctions. Both tend to show as streaks
or cracks in the lighting. They come mostly from tiny bevels, booleans, and pieces snapped together without merging
their vertices. Merge by Distance and Limited Dissolve clear most of them.

### Pieces and parts

Import with `--split`: each separate closed piece becomes its own Hull part, rather than the whole model being one part.
A nacelle that doesn't touch the hull is its own piece. Pieces are found by connected faces; Blender's object names
**don't carry through** the export and import, so the parts come in unnamed. Note which part is which from
`soh render` (section 7) if you'll need it.

Hull parts block walking and give the ship its collision shape; Mesh parts (`--target mesh`) can be walked through.
Every corner of a Mesh part must be inside the hull, or the game refuses to finalize the design
(`OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1260-1281`). Small details inside the hull can come in as Mesh parts, added to a design
with `--into`. Don't add them to the file you re-import the hull into while you shape it: that import replaces the
file. When and how to add them is in [section 8, "Mesh details"](#mesh-details).

### Landing gear and door sill

A landed ship rests on its **landing gear's feet**, not on the ground plane the in-game designer draws at the bottom
of the hull (`OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7163-7176`). Plan the height of each entry hatch's sill from the gear feet. For crew to
board from the ground, keep it within 2 m of them: this is a game rule. Crew ordered aboard from the ground go to the
nearest end of a walk path that is outside the hull and no more than 2 m above the ship's lowest point, hull and
gear together; an end lower than that point doesn't count either. The path is a hull door's, or one with its other end
in a room void, such as a ramp's, so a ramp whose foot is within 2 m also qualifies (crew don't yet use the paths
of Drydock's own `addBoardingRamp`; see [Boarding ramps](library.md#boarding-ramps)). Where an exterior ladder leads down from the
end, the game follows the ladder down instead, so a ladder that comes down to within 2 m of that point qualifies too
(`AuScParts::ClosestEntrance`, `OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7891-8034`). This is for a ship landed on its belly; one
landed on its tail measures along its length instead. The door's switch also works only from within 3 m
(`OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:4905`), and `soh check` notes a ground hull door that can't be reached from the
ground.

Gear modeled in Blender is a **stand-in** for placing the feet and checking the sill. Leave it out of the export:
imported as Hull, it's just more hull; imported as Mesh, it sits outside the hull, which is a game error. The real
landing-gear parts, which extend and retract, are set up in Drydock with **Moving Parts › Make Landing Gear**, or with Claude's
`make_gear` (refer to [Landing gear](guide/landing-gear.md)).

## 5. Script the build

Build the scene from a Python script rather than by hand. A change is then an edit and a rerun, every rebuild is the
same, and the scale, the anchors and the export settings are written down. The script below builds a small example
ship: a mirrored, chamfered hull with a tapered nose, two nacelles and two anchors. Save it as
`out/ship/build_ship.py`.

It clears the open file first, so run it in a .blend file of its own. In Blender, open it in the **Scripting**
workspace's text editor and press **Run Script** to build the scene. From a terminal, it builds the scene and exports
it in one go. The command needs Blender on your PATH; otherwise give its full path (on Windows, `blender.exe` in
Blender's install folder, quoted if the path has spaces):

```bash
blender --background --python out/ship/build_ship.py -- out/ship/ship.glb
```

```python
# build_ship.py: builds the whole ship from nothing, so every change is an edit here and a rerun.
# In Blender: Scripting workspace, open this file, Run Script (builds the scene).
# From a terminal: blender --background --python build_ship.py -- ship.glb (builds it and exports ship.glb).
import sys
import bpy
import bmesh
from mathutils import Matrix

# This script owns the file: everything in it is removed and built again.
for ob in list(bpy.data.objects):
    bpy.data.objects.remove(ob)
for me in list(bpy.data.meshes):
    bpy.data.meshes.remove(me)
for col in list(bpy.data.collections):
    bpy.data.collections.remove(col)

# Meters, unit scale 1. Blender is Z-up; the nose points along +Y and starboard along +X.
units = bpy.context.scene.unit_settings
units.system = 'METRIC'
units.scale_length = 1.0
units.length_unit = 'METERS'


def mesh_object(name, bm, collection):
    """A new object from a bmesh, linked into `collection`."""
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new(name, me)
    collection.objects.link(ob)
    return ob


ship = bpy.data.collections.new("Ship")
bpy.context.scene.collection.children.link(ship)

# The hull, starboard half only (x >= 0): 12 m long, 5 m wide, 4 m tall, the nose narrower and lower. It is centered
# on the origin, because the game takes the origin as the center of gravity and the hull must surround it.
bm = bmesh.new()
bmesh.ops.create_cube(bm, size=1.0)
for v in bm.verts:
    x, y, z = v.co
    v.co = ((x + 0.5) * 2.5, y * 12.0, z * 4.0)   # x 0 to 2.5, y -6 to 6, z -2 to 2
    if y > 0:                                      # the nose end
        v.co.x *= 0.4
        v.co.z = v.co.z * 0.5 - 0.8
# The face on the mirror plane goes, so the Mirror modifier joins the halves into one closed piece.
bmesh.ops.delete(bm, geom=[f for f in bm.faces if f.calc_center_median().x < 1e-6], context='FACES')
hull = mesh_object("Hull", bm, ship)
mirror = hull.modifiers.new("Mirror", 'MIRROR')
mirror.use_axis = (True, False, False)
mirror.use_clip = True
mirror.use_mirror_merge = True
bevel = hull.modifiers.new("Chamfer", 'BEVEL')
bevel.width = 0.15
bevel.segments = 1           # one flat chamfer: both of its edges stay hard in the game
bevel.limit_method = 'ANGLE'
bevel.angle_limit = 0.5236   # 30 degrees: only real corners get a chamfer

# A nacelle, starboard: a 16-sided tube along +Y, mirrored to port. It doesn't touch the hull, so --split makes each
# nacelle a part of its own.
bm = bmesh.new()
bmesh.ops.create_cone(bm, cap_ends=True, segments=16, radius1=0.6, radius2=0.6, depth=7.0)
bmesh.ops.rotate(bm, verts=bm.verts, cent=(0, 0, 0), matrix=Matrix.Rotation(1.5708, 3, 'X'))
bmesh.ops.translate(bm, verts=bm.verts, vec=(3.4, -2.0, -0.5))
nacelle = mesh_object("Nacelle", bm, ship)
nacelle.modifiers.new("Mirror", 'MIRROR').use_axis = (True, False, False)

# Anchors: the spaces the game needs, placed first. Wireframes, and left out of renders, so the export (limited to
# renderable objects) leaves them out.
anchors = bpy.data.collections.new("Anchors")
bpy.context.scene.collection.children.link(anchors)


def anchor(name, size, at):
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1.0)
    bmesh.ops.scale(bm, verts=bm.verts, vec=size)
    bmesh.ops.translate(bm, verts=bm.verts, vec=at)
    ob = mesh_object(name, bm, anchors)
    ob.display_type = 'WIRE'
    ob.hide_render = True
    return ob


anchor("Cabin", (2.8, 3.0, 2.8), (0.0, -2.0, -0.4))   # a 2.8 m room, its floor 1.8 m below the origin
anchor("Hatch", (0.4, 1.0, 2.0), (-2.05, -2.0, -0.8))  # the port hatch into it, its sill at the cabin floor

# Export when a file is named after "--".
args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
if args:
    bpy.ops.export_scene.gltf(
        filepath=args[0],
        export_format='GLB',                         # glTF Binary: one file, no separate .bin
        use_renderable=True,                         # Include, Limit to: Renderable Objects
        export_yup=True,                             # Transform: +Y Up
        export_apply=True,                           # Data, Mesh: Apply Modifiers
        export_texcoords=True,                       # Data, Mesh: UVs
        export_draco_mesh_compression_enable=False,  # Data: Draco Compression off
        export_meshopt_compression_enable=False,     # Data: Meshopt Compression off
    )
```

## 6. Export

File, Export, **glTF 2.0 (.glb/.gltf)**, with:

- Format: **glTF Binary (.glb)**. One file; `soh import` doesn't read a separate `.bin` (glTF Embedded also works).
- Include, Limit to: **Renderable Objects**, so anchors and stand-ins switched off for renders stay out (or
  **Selected Objects**, to export only what's selected).
- Transform: **+Y Up** on.
- Data, Mesh: **Apply Modifiers** on, **UVs** on. Loose Edges and Loose Points off: `soh import` reads faces only.
- Data: **Draco Compression** and **Meshopt Compression** off. `soh import` can't read compressed meshes and says so.

### OBJ export

A glTF file contains only triangles. If you want the quads and polygons to stay whole in Drydock, use File, Export,
**Wavefront (.obj)**, with:

- Transform: Forward Axis **-Z**, Up Axis **Y**, Scale **1.0**.
- Geometry: **Apply Modifiers** and **Apply Transform** on, **UV Coordinates** on, **Triangulated Mesh** off.
- Include: **Selected Only**, if you want to export only the selected objects.

`soh import` reads the file with the same options as a glTF file. The faces are stored in the companion data, not in the
game's part of the file, so they do not use the memory budget.

- A polygon with five or more corners must be flat to 0.001 ft. If it bends, the import splits it along the bend.
- Drydock's own OBJ export also writes whole faces. A face with a hole goes out as two or more polygons.

## 7. Import

Import as Hull parts, one part per piece, into a file that holds the hull and nothing else:

```bash
npm run soh -- import out/ship/ship.glb --out out/ship/ship-hull.SoH --split
```

It prints the triangles, the faces it turned round, the parts and the memory, then writes the design. Run
`npm run soh -- import --help` for every option.

If the `--out` file already exists, **it is replaced whole**, and the message says "Replaced": anything else in it,
such as Mesh details or work done in Drydock, is gone. That is why the hull has a file of its own. While you shape it
(this section and section 8), import into `ship-hull.SoH` as often as you like, and add nothing else to it.

Check the shape:

```bash
npm run soh -- check --shape out/ship/ship-hull.SoH
```

The shape notes are for faces lit from behind, collapsed and sliver faces, T-junctions in hulls, ragged seams, thin
wedges, flat bands on a smooth part and breaks in the light. The check itself
(`piece-inside-out`) finds a closed piece whose faces look inward. It cannot tell this of an open sheet: look at it with
the face orientation display. A clean hull has
no shape notes; its only notes are the memory estimates and the triangle count. A bare hull also gets errors for
everything a ship still needs: drives, power, a helm, rooms and doors. Those are expected at this stage and are
added in Drydock.

Look at it:

```bash
npm run soh -- render out/ship/ship-hull.SoH out/ship/ship.png --view three-quarter,left,top
```

## 8. Fit the hull to drawings

`soh fit` scores the design's outline against drawings of the ship, one view at a time.

1. **Make the references.** Crop each view (front, side, top, bottom) from the drawings into a PNG of its own: the ship as a
   solid dark shape on a plain light background, with nothing else touching it, and at least about 1,000 px along
   the ship's length (step 3 says why).
   - The **top** view goes nose up the page.
   - A **side** view can face either way: it is tried as drawn and mirrored, and the better one is used and named.
     Name it `left` (seen from port, nose to the left) or `right` (from starboard, nose to the right).
   - The **front** view is seen from ahead.
   - The **bottom** view is seen from below, nose up the page, so starboard is on the left (`--ref bottom=…`).
2. **Run the fit** with the sizes you chose (section 3), in feet: `--length-ft` for side, top and bottom drawings, and
   `--beam-ft` for front ones. `--height-ft` is only checked against the scaled drawings, which shows whether the
   drawings agree with each other. The example ship is 12 m long, 8 m wide across the nacelles and 4 m tall:

```bash
npm run soh -- fit out/ship/ship-hull.SoH --ref top=out/ship/refs/top.png --ref left=out/ship/refs/left.png --ref front=out/ship/refs/front.png --length-ft 39.37 --beam-ft 26.25 --height-ft 13.12 --out out/ship/fit
```

3. **Read the report.** For each view, `iou` is the share of the two outlines, laid together, that both cover: 1.000 is
   a perfect match, but the drawing's resolution caps it. A drawing's soft (anti-aliased) edge pixels are read as solid
   wherever they stand out from the background, so even a design that is exactly the shape drawn leaves a thin, even
   fringe of "reference only" all round, and scores under 1.000. Measured on a slim hull, a tenth as tall as it is
   long, that design scores about 0.96 against a drawing 300 px along the length, and about 0.99 at 1,200 px;
   stockier, straighter shapes score a little higher. Hence the 1,000 px in step 1. Check the pieces it found in
   each drawing and their sizes. It keeps every piece at least 5 % the size of the largest, so separate nacelles stay
   and small labels drop out, but a large label or arrow, or one touching the ship, is kept and lowers the score. It
   warns when a drawing looks like line art rather than a solid shape: fill the shape in before you trust that view's
   score. A part of a drawing nearly as pale as the paper is read as background: `--contrast n` (1 to 441, 40 when left
   out) sets how far from the paper a pixel must be, and a lower number reads a pale drawing.
4. **Read the overlays** in the `--out` folder, one `<view>-overlay.png` each: **red** is the reference only (the
   design is missing something), **blue** the design only (the design sticks out), **gray** both. A thin, even red
   fringe all round is the drawing's own edge pixels (step 3), not a hull that's too thin: don't fatten the hull to
   close it. Red that is thicker in one place, or blue anywhere, is the shape to work on. The score is center on center; for
   the overlay the reference is moved to where most edges agree, and `soh fit` prints how far.
5. **Adjust the model** in Blender (or in the script), export, import into `ship-hull.SoH` again (section 7), and fit again,
   until each view's score stops improving. Keep the anchors from section 2 where they belong while you do.

### Mesh details

Start the design you'll add to only once the hull is final: copy the hull file, and add the Mesh details and the work
in Drydock to the copy.

```bash
cp out/ship/ship-hull.SoH out/ship/ship.SoH
npm run soh -- import out/ship/details.glb --into out/ship/ship.SoH --out out/ship/ship.SoH --target mesh
```

`--into` keeps every part already in the file it names and adds the imported ones; the file is changed only because
`--out` names it too. It adds, and doesn't swap: importing a reworked hull `--into ship.SoH` leaves the old hull in
it as well, so the design has both.

If you want the Mesh details on while the hull is still changing, keep them in a file of their own and import the hull
`--into` a fresh copy of that file each time, so every round starts from the details and the newest hull alone:

```bash
npm run soh -- import out/ship/details.glb --out out/ship/details.SoH --target mesh
cp out/ship/details.SoH out/ship/ship.SoH
npm run soh -- import out/ship/ship.glb --into out/ship/ship.SoH --out out/ship/ship.SoH --split
```

Work done in Drydock can't be rebuilt that way, so start it once the hull is final.

## 9. Game test

Copy the `.SoH` (`ship-hull.SoH` for a first look at the bare hull, `ship.SoH` once you've added to it) into your
game's Blueprints/Spacecraft folder (or wherever you keep designs) and open it in the designer. Look at the shape
against the community ships you know, from every side and in the game's lighting.

A shell on its own won't pass Finalize: to fly it, give `ship.SoH` rooms, voids, doors, landing gear and systems in
Drydock, once the hull is final (section 8), then fly it and see it in the game's light.
