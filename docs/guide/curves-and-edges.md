# Curves and edges

In edit mode, select the faces you want to blend together and click **Smooth** under **Shape** on the right. The interior edges vanish, while the outer boundary edges keep whatever sharpness they already had.

## Round nose

1. Select the end face together with the faces bordering it.
2. Click **Smooth**.
3. Drag **Roundness** and release.

**Smooth** bulges the selection outward, adding length and thickness. **Roundness** rounds the silhouette off while preserving that length. If nothing curves, hard edges enclose your selection—include the next ring of faces and try again.

![Box hull end in three steps: flat, after Smooth, and after Roundness](../pictures/guide/curves-and-edges.webp)

## Single edges and faces

| Selection | Button | Result |
|---|---|---|
| Edges | **Hard** | Visible crease, straight or curved |
| Edges | **Soft** | Blended seamlessly across the edge |
| Edges | **Curved**, **Straight** | Controls whether the edge itself bends |
| Edges | **Segments** | Sets segment count from 1 to 64 (or automatic) for curved edges |
| Faces | **Single Curve** | Curved in one direction and straight in the other (**Along** or **Across**, also under **Mesh › Shape › Single Curve…**) |
| Faces | **Turn Diagonal** | Flips the internal diagonal across a curved face to smooth folds |
| Points | **Corner** | Stops curves at the point so the outline can break sharply |
| Points | **Continuous** | Lets curves flow smoothly through the point |

Click **Flat** to level curved faces again, or check **Straight new edges** so newly added edges stay straight by default. To shape a single edge precisely, select it alone and type values into **First End** and **Second End** under **Handles** (setting the direction and length leaving each end). Click **Curved** to reset custom handles.

## Rounded edges

- **Bevel:** Replaces an edge with a narrow rounded or angled strip. Select edges, press **Ctrl+B**, and drag the white dot. Textures flow across the bevel at true scale.
- **Fillet:** Builds a rounded transition between two parts, such as a wing meeting a fuselage. In object mode, select one part, **Shift**-click the part you want to keep, and click **Fillet**. Both merge into a single part.
- **Subdivide creases:** When subdividing in object mode, use **Crease weight** (`0` to `1`, default `1`) beside **Sharp edges** to control how strongly marked edges resist rounding.

Bevels cleanly close every corner no matter how many edges meet there. When space gets tight, behavior depends on the part type:

| Part | Bevel behavior |
|---|---|
| Lofts and imported parts | Narrows only at the tight spot. An edge between two narrow corners stays even. Edges with zero room remain sharp, and the status bar names the location |
| Shapes added in Drydock | Uses one width across all edges. If it does not fit, Drydock offers the widest width that works |

## Lost curves

**Subdivide**, **Decimate**, **Fillet**, **Shell**, **Deform**, **Symmetrize**, **Conform to surface**, and **Bridge** between two parts straighten all curved edges on a part. Finish those operations before rounding the hull.

## Imported hulls

The buttons above work on imported parts too, but when an imported hull gets its curves from many small faces, adjust shading rather than geometry:

- **Smooth by angle** under **Object › Shading** or **Mesh › Shading** affects the whole part: edges sharper than the angle stay creased, shallower ones look smooth.
- **Shade Smooth**, **Shade Flat**, **Mark Sharp**, and **Clear Sharp** under **Mesh › Shading** target selected faces and edges. Run them after **Smooth by angle**, because **Smooth by angle** overwrites them.

If individual faces still shade too dark or look creased, see [Surface problems](surface-problems.md).
