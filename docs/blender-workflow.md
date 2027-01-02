# Blender workflow

Drydock's built-in hull tools — section lofts, cuts, slices, bevels, fillets, live symmetry, and more (see [Hull tools](library.md#hull-tools)) — are the default way to shape a ship directly in the design. Blender remains a full option if you prefer modeling your outer hull there. Sections 2, 3, and 8 (anchors, scale, and fitting to reference drawings) apply equally to both workflows.

This guide walks a hull from an empty Blender scene into OpenShores / Shores of Hazeron: scene setup, modeling rules matching game limits, export, import, scoring silhouettes against reference drawings, and testing in-game. It uses plain Blender (verified on Blender 5.3) and this repository set up via [Build and change Drydock](development.md#build-and-start-the-app).

Blender builds only the exterior form. Drydock adds game-specific elements: Hull and Mesh parts, rooms, voids, doors, landing gear, systems, and validation checks. For rigged `.osmm` v2 models and `.osma` animation clips used in mod packs, see [Mods and Play with Mods](guide/mods.md#animated-model-rigs-osmm-v2-and-osma) and **Help › Mod Authoring Guide**.

Run every `soh` command below from `packages/tools`. Examples store working files in `packages/tools/out/ship/` (gitignored), though any folder works. Commands in sections 3 and 4 show optional import flags on your own export — for the included example ship, run them after section 6.

```bash
cd packages/tools
```

## 1. Set up the scene

- **Units:** Under Scene Properties › Units, set Unit System to **Metric**, Unit Scale to **1.000**, and Length to **Meters**. glTF stores meters, and `soh import` reads meters unless `--units` overrides it.
- **Axes:** Keep Blender's Z-up convention, pointing the ship's nose along **+Y** and starboard along **+X**. Exporting with **+Y Up** and importing with `soh import` (default `--up y`) preserves axes exactly without mirroring:

  | Blender | Drydock and OpenShores |
  |---|---|
  | +X | +x, starboard |
  | +Y (nose) | +y, forward |
  | +Z | +z, up |

  Export rotates Z-up into glTF Y-up, and import rotates it back cleanly. Because Blender's Front view (Numpad 1) looks along +Y, it displays the stern; Back view (Ctrl+Numpad 1) displays the nose.
- **Origin:** Keep the world origin inside the hull. The game treats the origin as the center of gravity, and Finalize halts with "CG outside design extents" if it lies outside the bounding box covering all Hull parts (`OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:665-742`; bounding box computed at `OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:1986`). Inside the bounding box satisfies Finalize, and inside the hull itself is the safest target.

## 2. Place the anchors

Before refining exterior curves, block out every required interior opening and space from your reference drawings — entry hatches, landing bays, and the cockpit — as plain boxes. Model the hull around them so curves, fairings, and nacelle pylons never slice through a doorway. See section 4 for hatch sill rules.

Put anchors in a dedicated collection, set **Object Properties › Viewport Display › Display As** to **Wire**, and turn off **Object Properties › Visibility › Renders**. Exporting only renderable objects (section 6) keeps anchors out of the `.glb`.

After each import (section 7), convert anchor corners to feet using your `--units` factor and verify against the hull: no Hull part should cut across a hatch opening, cockpit, or bay entrance.

## 3. Choose the scale

Published dimensions establish a ship's **proportions**; its in-game size is up to you:

- Community guidance on the OpenShores wiki targets roughly 3 m rooms (a 2.8 m room void). Ships drawn for film or TV often shrink below that at canonical size. Low headroom generates a check note rather than a hard error, so slightly lower ceilings are acceptable when the silhouette demands it.
- Choose **one uniform scale factor** for the whole ship and hold it constant. Stretching one axis to fit a room distorts the shape.
- Evaluate your fit score (section 8) at the scaled size by multiplying each published dimension by your factor.

Scale either inside Blender or during import with `--units` (feet per Blender unit). For example, a 1.25x factor uses `3.28084 × 1.25 = 4.101`. Replace `ship.glb` with your own export (or run after section 6 with the example ship):

```bash
npm run soh -- import out/ship/ship.glb --out out/ship/ship-125.SoH --split --units 4.101
```

## 4. Modeling rules

### Triangle budget

Blueprints must stay under OpenShores's **120,000,000-byte** memory cap. A flat triangle costs 171 bytes, and a smooth-shaded triangle (unique corner normals) costs up to 243 bytes — filling an empty ship with roughly 490,000 to 700,000 triangles (0.14% to 0.2% per 1,000 triangles). Leave headroom for interiors, textures, and fittings.

- Every quad converts to 2 triangles, and an n-gon becomes `n − 2` triangles — even when left intact as a polygon.
- A **Mirror** modifier doubles triangle count.
- **Subdivision Surface** quadruples face count per level: a 500-quad cage becomes 8,000 quads (16,000 triangles, ~2–3% of the budget) at level 2. Use the lowest smooth level and keep large flat panels unsubdivided.
- `soh import` prints triangle count and budget percentage before writing. Exceeding 101% still writes the output file, along with a warning that Finalize will reject it until trimmed down.

### Modifiers and tools

Mirror, Subdivision Surface, Bevel, Solidify, Boolean, and curves swept along bevel profiles all export cleanly because export applies modifiers and converts curves to meshes. Watch two caveats:

- **Booleans** often produce skinny sliver triangles and loose vertices along cuts. Apply the modifier, then run **Mesh › Clean Up › Merge by Distance** and **Limited Dissolve**.
- **Solidify** adds back faces to thin plates. Without thickness, a single sheet disappears from behind.

### Face direction

OpenShores renders only front faces. Enable **Face Orientation** in Viewport Overlays (blue is outside, red is inside — no outside surface should show red), and turn on **Backface Culling** in Viewport Shading to preview real visibility. Run **Mesh › Normals › Recalculate Outside** (**Shift+N**) to fix closed pieces.

`soh import` keeps file winding and flips only faces that disagree with their connected piece (reporting them as "turned round"). Pass `--winding file` when you want exact authored winding preserved, such as single-sided interior kit pieces.

### Apply the scale

Apply object scale (**Object › Apply › Scale**, or **Ctrl+A**) before adding modifiers. Bevel widths and Solidify thickness read object-local units, so non-uniform scale produces skewed chamfers and wall thicknesses.

### Hard edges

By default (`--normals smooth` and the in-app **File › Import…** panel), Drydock recomputes creases on import: edges sharper than **40°** stay hard, while gentler angles shade smooth. Pass `--normals file` to `soh import` to preserve exported normals—including Blender custom or weighted normals—from OBJ and glTF files (STL has no vertex normals; any corners without a normal fall back to computed shading).

- Circular cross-sections need at least 10 segments (36° per step) to shade round; a 16-sided cylinder reads smooth.
- For the default recomputed mode, create creases with real geometry: a sharp 90° corner stays hard, a 1-segment Bevel creates a 45° chamfer with two hard edges, and a Bevel with 3 or more segments keeps steps at 30° or less so they shade smoothly.
- Override the global threshold with `--crease <degrees>`, or preserve custom/weighted normals directly with `--normals file`:

```bash
npm run soh -- import out/ship/ship.glb --out out/ship/ship-crease30.SoH --split --crease 30
```

### Slivers and T-junctions

`soh check --shape` flags sliver faces narrower than 0.01 ft (3 mm) and less than a tenth as wide as they are long, plus T-junctions where a vertex rests unmerged on a neighboring face edge. Both cause lighting streaks or cracks, usually originating from tiny bevels, booleans, or unmerged overlapping pieces. Merge by Distance and Limited Dissolve clear most of them.

### Pieces and parts

Pass `--split` so each disconnected closed piece becomes a separate Hull part instead of merging the entire file into one part (unconnected nacelles become separate parts). Detection relies on connected topology; Blender object names **do not** carry across export/import, so identify parts visually via `soh render` (section 7).

Hull parts block movement and define collision; Mesh parts (`--target mesh`) allow walking straight through. Every corner of a Mesh part must remain inside the hull, or Finalize fails (`OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1260-1281`). Import interior Mesh details into your ship file with `--into` only after locking the outer hull — see [section 8, "Mesh details"](#mesh-details).

### Landing gear and door sill

A landed ship rests on its **landing gear feet**, not on the designer's hull-bottom ground plane (`OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7163-7176`). Measure entry hatch sill height from those gear feet. To let crew board from the ground, keep the exterior end of the walk path — a hull door or a ramp/ladder leading into a room void — within **2 m** above the ship's lowest point (hull and gear combined; points below it do not count). Drydock's `addBoardingRamp` builds the walkable ramp, voids, and switches, while `addRampPath` adds the crew walk path down the ramp (see [Boarding ramps](library.md#boarding-ramps)); note that crew ordered aboard from the ground can still stall at the ground end. If an exterior ladder drops down from the opening, the game follows it to the bottom (`AuScParts::ClosestEntrance`, `OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7891-8034`). Tail-landed ships measure along their length instead. Door switches operate within **3 m** (`OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:4905`), and `soh check` flags unreachable ground hull doors.

Model landing gear in Blender only as a placement stand-in and omit it from export (as Hull it acts as static hull; as Mesh outside the hull it fails Finalize). Build real retractable gear in Drydock with **Moving Parts › Make Landing Gear** or `make_gear` (see [Landing gear](guide/landing-gear.md)).

## 5. Script the build

Authoring your hull with a Python script keeps rebuilds deterministic: every tweak is an edit and rerun, and your scale, anchors, and export flags stay documented in code. The script below generates an example ship — a mirrored, chamfered hull with a tapered nose, two nacelles, and two anchors. Save it as `out/ship/build_ship.py`.

It clears the open scene first, so run it inside a dedicated `.blend` file. In Blender's **Scripting** workspace, open the file and click **Run Script** to build the scene. From a terminal, build and export in one command (add Blender to your PATH, or quote the full path to `blender.exe` on Windows):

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
# nacelle a separate part.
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

Choose **File › Export › glTF 2.0 (.glb/.gltf)** with these options:

- **Format:** **glTF Binary (.glb)** — a single file (`soh import` does not read external `.bin` buffers; glTF Embedded also works).
- **Include › Limit to:** **Renderable Objects** to exclude anchors and stand-ins hidden from renders (or **Selected Objects** to export a subset).
- **Transform:** **+Y Up** enabled.
- **Data › Mesh:** **Apply Modifiers** on, **UVs** on; leave Loose Edges and Loose Points off (`soh import` reads faces only).
- **Data:** **Draco Compression** and **Meshopt Compression** off (`soh import` rejects compressed meshes).

### OBJ export

glTF triangulates everything. To keep quads and n-gons intact inside Drydock, choose **File › Export › Wavefront (.obj)**:

- **Transform:** Forward Axis **-Z**, Up Axis **Y**, Scale **1.0**.
- **Geometry:** **Apply Modifiers**, **Apply Transform**, and **UV Coordinates** on; **Triangulated Mesh** off.
- **Include:** **Selected Only** if exporting a subset.

`soh import` accepts OBJ files with the same options as glTF. Polygon topology is kept in Drydock's companion data rather than the game's blueprint memory budget.

- Faces with 5 or more corners must stay flat within `0.001 ft`; bent polygons split during import.
- Drydock's OBJ export preserves whole faces as well (faces containing holes split into two or more polygons).

## 7. Import

Import into a dedicated hull-only `.SoH` file using `--split` so each disconnected piece becomes a Hull part:

```bash
npm run soh -- import out/ship/ship.glb --out out/ship/ship-hull.SoH --split
```

The command prints triangle counts, flipped ("turned round") faces, part count, and memory usage before saving. Run `npm run soh -- import --help` to see all options.

If `--out` already exists, **it is completely overwritten** (logged as "Replaced"), erasing any Mesh details or Drydock edits inside it. Keep `ship-hull.SoH` strictly for bare hull iterations while running sections 7 and 8.

Inspect geometry quality:

```bash
npm run soh -- check --shape out/ship/ship-hull.SoH
```

Shape checks report inside-out faces, collapsed or sliver faces, hull T-junctions, ragged seams, thin wedges, flat bands on smooth parts, and shading lines. (`piece-inside-out` catches closed inverted shells, not open single sheets — verify open sheets with Face Orientation.) A clean hull leaves only triangle and memory notes; missing drives, power, helm, rooms, and doors are expected until added in Drydock.

Render quick verification views:

```bash
npm run soh -- render out/ship/ship-hull.SoH out/ship/ship.png --view three-quarter,left,top
```

## 8. Fit the hull to drawings

`soh fit` scores your design silhouette against orthographic reference drawings, one view at a time.

1. **Prepare references.** Crop each view into a separate PNG showing a solid dark silhouette on a clean light background, with nothing touching the ship and at least ~1,000 px along the ship's length:
   - **top:** nose pointing up the page.
   - **side:** either direction works — `soh fit` evaluates both normal and mirrored orientations and prints the better fit. Name the view `left` (port side, nose left) or `right` (starboard side, nose right).
   - **front:** looking aft from ahead.
   - **bottom:** looking up from below with the nose up (starboard on the left), passed as `--ref bottom=…`.
2. **Score the fit.** Pass your scaled dimensions (section 3) in feet: `--length-ft` governs side, top, and bottom views, `--beam-ft` governs front, and `--height-ft` checks consistency across drawings. For the 12 m × 8 m × 4 m example ship:

```bash
npm run soh -- fit out/ship/ship-hull.SoH --ref top=out/ship/refs/top.png --ref left=out/ship/refs/left.png --ref front=out/ship/refs/front.png --length-ft 39.37 --beam-ft 26.25 --height-ft 13.12 --out out/ship/fit
```

3. **Interpret the report.** `iou` measures overlap between reference and hull (`1.000` is exact, though anti-aliased edges cap practical scores slightly lower). Because soft edge pixels count as solid, even an exact match leaves a thin, uniform fringe of "reference only" around the perimeter — measured on a slim hull (10:1 length-to-height), scores cap around `0.96` at 300 px and `0.99` at 1,200 px, which is why step 1 calls for ≥ 1,000 px. Check the detected pieces: `soh fit` keeps every piece at least 5% as large as the largest (preserving detached nacelles while filtering tiny labels), but large callouts or touching arrows drag down the score. It also warns on line art — fill silhouettes solid before trusting scores. Use `--contrast n` (`1` to `441`, default `40`) if pale drawing strokes are misclassified as background.
4. **Inspect overlays.** Each `<view>-overlay.png` in `--out` marks **red** for reference-only (missing hull), **blue** for hull-only (overhanging geometry), and **gray** for overlap. Ignore a thin, uniform red fringe caused by anti-aliasing; fix concentrated red pockets or any blue overhang. The score evaluates center-to-center alignment, while overlays shift the reference to best-edge alignment and print the offset.
5. **Iterate.** Adjust the model (or script), re-export, re-import into `ship-hull.SoH`, and re-score until scores stop improving. Keep your section 2 anchors clear as you tweak.

### Mesh details

Wait until the hull shape is locked, then copy `ship-hull.SoH` to `ship.SoH` and append Mesh details plus all Drydock interior work to that copy:

```bash
cp out/ship/ship-hull.SoH out/ship/ship.SoH
npm run soh -- import out/ship/details.glb --into out/ship/ship.SoH --out out/ship/ship.SoH --target mesh
```

`--into` preserves existing parts and appends imported parts — it never replaces matching hulls. Re-importing a revised hull `--into ship.SoH` leaves both old and new hulls inside the file.

If you want to preview Mesh details while the hull is still changing, store the details alone in `details.SoH`, copy it fresh each round, and import the updated hull `--into` that copy:

```bash
npm run soh -- import out/ship/details.glb --out out/ship/details.SoH --target mesh
cp out/ship/details.SoH out/ship/ship.SoH
npm run soh -- import out/ship/ship.glb --into out/ship/ship.SoH --out out/ship/ship.SoH --split
```

Drydock edits cannot be replayed automatically this way, so start interior and system work only once the hull is final.

## 9. Game test

Copy your `.SoH` (`ship-hull.SoH` for an early silhouette check, or `ship.SoH` once outfitted) into OpenShores's Blueprints/Spacecraft folder and inspect it in the game designer from every angle under live lighting.

A bare shell will not pass Finalize. Complete rooms, voids, doors, landing gear, and systems in Drydock (after locking the hull in section 8), then take it into flight to confirm appearance and handling.
