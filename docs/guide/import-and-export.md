# Import and export

**File › Import…** reads OBJ, glTF, GLB and STL files up to 64 MiB. **File › Export…** writes OBJ and GLB.

Choose OBJ if you can. It keeps faces whole, while the others hold only triangles, which are tedious to select and shape.

## Import

The model lands with its origin at the 3D cursor. Before you click **Apply**, check:

- **Size:** compare the figures under **Result** with what you expect. If they are wrong, change **Unit**.
- **Up axis:** change it if the model lies on its side.
- **Part type:** **Hull** for the ship's body, which counts toward its volume. **Mesh** for detail, which doesn't.
- **Memory:** a detailed model can use up much of the [blueprint](blueprint-size.md).

The shape comes with its UVs, but without pictures and materials. Set those on the **Surface** tab.

## Inside out

The game shows only the front of a face. If you look through the near side of the model and see the far one, import it again with **Winding** set to **Outward**. **Face Orientation** over the view shows the back of every face in red.

## Triangles

After an STL, glTF or GLB import, use **Object › Join Flat Faces**. Every flat area becomes one face, and the shape stays the same.

## Curves and cuts

An imported part starts with straight edges only. If it looks faceted, see [Imported hulls](curves-and-edges.md#imported-hulls). Before you cut it, see [Change a cut](holes-and-pockets.md#change-a-cut).

## Export

Select the parts, or choose **Whole design**. Hidden parts are left out. **Format** starts at **GLB**, so switch it to **OBJ** to keep faces whole.

## Changed models

An import always adds a new part. To replace one that you changed in another program:

1. Press **Shift+S** and choose **Cursor to World Origin**. A model that was exported from Drydock then lands where it was.
2. Import the file.
3. Delete the old part.

Color, textures, cuts and anything else you did to the old part in Drydock are gone with it. Get the shape right in the other program first.
