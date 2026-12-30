# Sections

**Loft** builds a parametric part—called a form—out of cross-sections arranged along a central axis, and keeps those sections editable afterward. It works best for nacelles, tanks, tubes, domes, and long bodies whose profile shifts along their length. For simpler flat-sided hulls, start from a box and extrude [segments](hull-shape.md#segments).

You can also turn an existing primitive or **Hull**/**Mesh** part into a form with **Convert to Loft** in **Item** or the **Add** panel.

## New form

1. On the **Model** tab outside edit mode, click **Loft** on the tool shelf to place a block at the 3D cursor.
2. Pick **Block**, **Ellipse**, or **Rounded Box**.
3. Pick the **Direction** the sections follow: **Bow to Stern** for a fuselage or nacelle, **Center to Side** for a pylon or wing root, or **Bottom to Top** for a dome or vertical stack.
4. For **Ellipse** or **Rounded Box**, set **Points per Section** (and **Corner radius** from `0` to `50`% for **Rounded Box**).

Click **Edit Sections** on the **Form** card to open the side profile beside the viewport, with the active cross-section editor directly below it.

## Sections

- **Shape:** Drag a corner to reshape the outline. Drag an edge to insert a new corner. Use **Radius** to round the selected corner.
- **Position:** Drag a section line left or right in the side profile.
- **Add:** Pull the dot between two sections to insert one there, or click **Add End Section** to lengthen the form.
- **Ends:** Use **Closed ends** (**Both**, **Start**, **End**, or **None**) to open or cap either end.

**Scope** controls how far dragging a corner propagates: **This Section**, **Nearby**, or **All**.

Under **Form** on the right, enable **Smooth** to curve the hull through the sections instead of connecting them with straight stretches. Enable **Symmetry** to keep both halves of each section identical. To mirror an off-center nacelle across the ship, move the form off the centerline and enable **Both Sides** directly on the **Form** card (see [Symmetry and copies](symmetry-and-copies.md)). Use **Clear Cuts** on the **Form** card to remove recorded cuts from the form.

![Round loft form with four sections beside its side outline and section editor](../pictures/guide/sections.webp)

## Holes

Under **Holes** on the **Form** card, click **Add Hole** (or **Add Another Hole**) to carve hollow interiors such as engine cowls, tunnels, or bays directly in the loft:

- **Match Outer:** Follows the outer profile offset inward by **Wall thickness**.
- **Custom:** Gives the hole its own editable sections with independent **Symmetry**.
- **Edit in 2D:** Opens the hole loop in the cross-section editor. Switch between loops using the **Outer**, **Hole 1**, and **+** tabs.
- **Back wall:** Closes the far end of the hole instead of cutting all the way through.
- **Remove:** Deletes the hole from the form.

## Canopy windows

To turn a lofted form into a translucent 3D canopy while keeping its cross-sections editable, click **Make Window** on the **Form** card. You can also start one directly with **Loft New Canopy** under **Interior › Layout › Window › Canopy Window**.

## Attached parts

Plates, ribs, and small detail parts touching a form adapt along with it when you adjust sections. To stop a part from following, select it and set **Attached to** to **Nothing**.

## Editing in edit mode

The **Form** card shows a **Loft** badge while sections are live. Finish shaping your sections before entering edit mode on a form, because edit-mode changes lock the sections and switch the badge to **Edited Mesh**. **Restore Sections** unlocks them again, but discards all edit-mode geometry changes. Cuts, doors, and windows are preserved.
