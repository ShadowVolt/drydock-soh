# Curves and edges

In edit mode, select the faces that should run into each other and click **Smooth**, under **Shape** at the right. The edges between them disappear. The edge around the selected faces stays as it was, so a hard edge there stays hard.

## Round nose

1. Select the end face and the faces around it.
2. Click **Smooth**.
3. Drag **Roundness** and let go.

**Smooth** bulges the faces outward, so the end gets longer and thicker. **Roundness** rounds it off and keeps that length. If nothing bends, the faces end at hard edges all around: select the next faces as well.

![Box hull end in three steps: flat, after Smooth, and after Roundness](../pictures/guide/curves-and-edges.webp)

## Single edges and faces

| Selection | Button | Result |
|---|---|---|
| Edges | **Hard** | A visible edge, straight or curved |
| Edges | **Soft** | No visible edge |
| Edges | **Curved**, **Straight** | The run of the edge itself |
| Faces | **Single Curve** | Bent one way and straight the other, like the side of a barrel |
| Points | **Corner** | Curves end here, so the outline can break |
| Points | **Continuous** | Curves run on through the point |

**Flat** levels faces again. To bend one edge your own way, select it alone and type its **Handles**: which way each end sets off, and how far. **Curved** undoes that.

## Rounded edges

- **Bevel:** a narrow rounded or slanted strip in place of an edge. Select the edges, press **Ctrl+B** and drag the white dot. The texture runs on over the bevel at its true size.
- **Fillet:** a rounded join between two parts, such as a wing and a body. In object mode, select one part, **Shift**-click the one to keep, and click **Fillet**. The two become one part.

A bevel closes every corner, however many edges meet there. Where room is short, it depends on the part:

| Part | Bevel |
|---|---|
| Lofts and imported parts | Narrower only at the tight spot. An edge between two narrow corners gets an even bevel. An edge with no room stays sharp, and the status bar names the place |
| Shapes added in Drydock | One width for all edges. If it doesn't fit, Drydock offers the widest that does |

## Lost curves

**Subdivide**, **Decimate**, **Fillet**, **Shell**, **Deform** and **Symmetrize** make all curved edges of a part straight. So does **Bridge** between two parts. Use them before you round the hull.

## Imported hulls

The buttons above work on an imported part too. But where its roundness is built from many small faces, change only the light, not the shape:

- **Smooth by angle**, under **Object › Shading**, does the whole part: edges that bend less than the angle look smooth.
- **Shade Smooth** and **Mark Sharp**, under **Mesh › Shading**, work on selected faces and edges. Use them second, because **Smooth by angle** replaces them.

If single faces still look too dark or creased, see [Surface problems](surface-problems.md).
