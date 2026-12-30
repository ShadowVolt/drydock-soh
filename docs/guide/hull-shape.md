# Hull shape

Select a face, press **E** to pull out a new segment, or slice a loop around the hull with **Loop cut** and reshape it. Those two tools cover most hulls.

Check which mode each tool expects before starting:

- **Edit mode only** (press **Tab**, then **1** for points, **2** for edges, or **3** for faces): **Loop cut**, **Push-pull**, **Inset**, **Bevel**, and **Knife**.
- **Object mode:** **Subdivide**, **Decimate**, **Shell**, **Deform**, **Fillet**, **Cut**, **Plates**, **Array**, and **Symmetrize**.
- **Both modes:** **Slice**, **Bridge**, and **Conform to surface**.

## Starting shapes

The **Add** menu creates parametric primitives—**Box**, **Wedge**, **Cylinder**, **Cone**, **Sphere**, **Capsule**, and **Torus**—and keeps their dimensions editable under **Item** with a **Parametric** badge, **Edit Shape** (**Tab**), and an inline **Convert to Loft** control (pick an **Axis** and **Sections** from 2 to 15). In the **Add** panel itself, you can also set **Part type** (**Hull** or **Mesh**), **Texture** (**Plain** or **Default texture**), or click **Convert to Loft**. Existing **Hull** and **Mesh** parts expose **Convert to Loft** in **Item** too.

To convert a single convex quad on a face-list part into its own part, switch to edit mode with **Faces** selection and choose **Make Face into Part…**. In **Item**, the **Type** conversion controls also let you use **Fit to single quad** or **Add front quad**. If you are wrapping a hull around an interior layout, see **Wrap Hull** and **Shrinkwrap Hull** under **Interior › Layout**.

## Segments

Select an end face, press **E**, move the pointer, and click. The new end face stays selected so you can immediately reshape it:

- Press **S** to scale the whole face, **S**, **X** for width only, or **S**, **Z** for height only.
- Press **G**, **Z** to raise or lower it for a drooping bow or raised stern.

Extruding works on any face, so you can pull a fin straight out of a side wall. To extend the hull without adding a segment, drag the arrow on the selected face instead.

New segments start with a hard edge around them. See [Curves and edges](curves-and-edges.md) to smooth them out.

## Rings

When you need more detail in the middle of a hull, add a ring with **Loop cut**: press **Ctrl+R**, click an edge the ring should cross, and press **Enter**. Scroll the mouse wheel before clicking to insert multiple rings at once.

A new ring keeps the existing silhouette until you move it. **Alt**-click one of its edges to select the whole ring, then use **G** or **S** to sculpt it, or press **G**, **G** (or **Shift+V**) to slide it along the hull.

Loop cuts only travel through four-sided faces.

## Knife

When a ring cannot put an edge where you need it, press **K**, click from edge to edge, and press **Enter**. Closing an outline on a flat face creates a new face you can push in or pull out.

## Soft bulges

Press **O** to toggle **Proportional** editing. Nearby points follow **G**, **R**, and **S**, with less effect the farther they sit from your selection. Scroll the mouse wheel during the move to resize the falloff radius.

Proportional editing only moves existing points, so add a few rings first if you want a long, smooth bulge.

## Taper, twist and bend

**Deform** on the tool shelf reshapes an entire part at once. Exit edit mode, select the part, click **Deform**, and pick **Taper**, **Twist**, or **Bend**. Drag the two marks on the axis to define where the deformation begins and ends.

A bend needs rings along its length; otherwise it turns into a few flat segments. **Deform** straightens curved edges, so run it before rounding the hull.

## Conform to surface

**Conform to surface** works in both object and edit mode to wrap a **Hull** or **Mesh** part—or selected faces—onto another target surface. Pick the part to move and **Shift**-click the target (or choose it in the panel), then tune:

- **Surface offset:** Clearance above the target surface (drag vertically in the viewport to adjust live).
- **Thickness:** Keeps solid depth when wrapping a part.
- **Projection direction:** **Nearest**, **Down**, **Up**, or **Custom** (with X/Y/Z fields).
- **Distance limit:** Maximum distance a point can travel to reach the target.

**Conform to surface** straightens curved edges and ignores live **Symmetry**.

## Fewer points

| Command | Key | Result |
|---|---|---|
| **Merge** | **M** | Collapses selected points into a single point |
| **Dissolve** | **X** or **Delete** menu (`Mesh › Dissolve…`) | Opens the Delete menu with **Points**, **Edges**, **Faces**, **Dissolve points**, **Dissolve edges**, **Dissolve faces**, and **Collapse**; dissolving merges surrounding faces and keeps the hull closed. **Mesh › Dissolve…** has no default shortcut |
| **Delete** | **X** or **Delete** | Opens the same menu; deleting removes the faces too, leaving an open hole |

To remove an entire ring, select it and choose **Dissolve edges**. **Cut**, **Slice**, and **Plates** all require a closed hull.
