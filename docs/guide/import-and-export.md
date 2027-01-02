# Import and export

**File › Import…** accepts OBJ, glTF, GLB, and STL files up to 64 MiB. **File › Export…** writes OBJ and GLB.

This workflow imports ship hull and detail geometry. To convert Blender `.glb` rigs and animations into `.osmm` v2 and `.osma` files for mod packs, see [Mods and Play with Mods](mods.md#animated-model-rigs-osmm-v2-and-osma) and **Help › Mod Authoring Guide**.

Prefer OBJ whenever possible. It preserves whole multi-sided faces, while the other formats split everything into triangles that are slower to select and edit.

## Import

Imported models land with their origin at the 3D cursor. Before clicking **Apply**, check the five import settings:

- **Unit:** **Meters**, **Centimeters**, **Millimeters**, **Feet**, or **Inches**.
- **Up axis:** **Y** or **Z**—change it if the model comes in lying on its side.
- **Part type:** **Hull** for structural body parts that count toward ship volume, or **Mesh** for non-structural detail.
- **Winding:** **Majority** (aligns flipped faces to match most of their piece), **Outward** (orients closed shells outward), or **Unchanged**.
- **Separate loose parts:** Splits disconnected pieces into separate parts instead of importing one combined part.

Under **Result**, size and memory are shown as read-only preview readouts. Check the dimensions against what you expect, and watch memory carefully so dense meshes do not crowd your [blueprint](blueprint-size.md) budget.

UV coordinates import with the geometry, while images and materials do not. Assign textures and finishes on the **Surface** tab.

## Inside out

The game draws only the front side of each face. If you can see straight through the near wall to the back wall, re-import with **Winding** set to **Outward**. Toggle **Face Orientation** above the viewport to highlight back-facing surfaces in red.

## Triangles

After importing STL, glTF, or GLB, run **Object › Join Flat Faces**. It combines coplanar triangles back into single faces without changing the silhouette.

## Curves and cuts

Imported parts start with straight edges only. If a rounded surface looks faceted, see [Imported hulls](curves-and-edges.md#imported-hulls). Before adding boolean cuts, see [Change a cut](holes-and-pockets.md#change-a-cut).

## Export

Select specific parts or choose **Whole design** (which exports only shown **Hull** and **Mesh** parts). Hidden parts and parts outside local view are excluded. Choose **Unit** and **Up axis** to match your target tool. **Format** defaults to **GLB**—switch it to **OBJ** to preserve whole faces.

## Changed models

Importing always creates a new part. To swap in a model you revised in another program:

1. Press **Shift+S** and choose **Cursor to World Origin** so a model exported from Drydock drops straight back into place.
2. Import the updated file.
3. Delete the old part.

Colors, textures, cuts, and any other Drydock edits on the old part do not carry over. Finalize the geometry in the external program before importing.
