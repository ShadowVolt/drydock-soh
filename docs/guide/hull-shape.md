# Hull shape

Select a face and press **E** for a new segment, or cut a ring around the hull with **Loop cut** and move it. Most hulls need no more.

Everything here except **Deform** works in edit mode: **Tab**, then **1** for points, **2** for edges, **3** for faces.

## Segments

Select the end face, press **E**, move the pointer and click. The end stays selected:

- **S** scales it. **S**, **X** changes only the width, **S**, **Z** only the height.
- **G**, **Z** raises or lowers it, for a drooping bow or a raised stern.

Any face will do, so a fin can grow out of a side. To make the hull longer without a new segment, drag the arrow on the selected face instead.

Each new segment starts with a hard edge around it. [Curves and edges](curves-and-edges.md) makes it round.

## Rings

Where there is nothing to pull on, cut a ring with **Loop cut**: **Ctrl+R**, click an edge that the ring should cross, **Enter**. The wheel over the edge gives several rings.

A ring changes nothing until you move it. Select it with **Alt**-click on one of its edges. **G** and **S** shape the hull there, and **Shift+V** slides it along the hull.

Rings run only through faces with four sides.

## Knife

For an edge that a ring can't give, press **K**, click from edge to edge and press **Enter**. A closed outline on a flat face becomes a face of its own, which you can pull out or push in.

## Soft bulges

Press **O** to turn on **Proportional**. Points near the selected ones now follow **G**, **R** and **S**, less the farther away they are. The wheel changes the reach during the move.

It only moves points that exist, so a long smooth bulge needs a few rings first.

## Taper, twist and bend

**Deform** on the tool shelf changes a whole part. Leave edit mode, select the part, click **Deform** and choose **Taper**, **Twist** or **Bend**. The two marks on the axis set where the change starts and ends.

A bend needs rings along its length, or it comes out as a few flat pieces. Curved edges become straight, so do this before you round anything.

## Fewer points

| Command | Key | Result |
|---|---|---|
| **Merge** | **M** | The selected points become one |
| **Dissolve** | **X** | Points or edges go, and the faces around them join. The hull stays closed |
| **Delete** | **X** | The faces go as well and leave an opening |

To take out a ring, select it and choose **Dissolve edges**. **Cut**, **Slice** and **Plates** need a closed hull.
