# Holes and pockets

**Cut** carves a shape out of a hull to create intakes, wells, notches, or through-holes.

For windows, doors, and ship access points, use **Window** (including **Wall Window** and 3D **Canopy Window**), [Opening](doors-and-windows.md), and [Entrance](entrances.md) on the **Interior** tab instead. Those cut the hull automatically and add the metadata characters need to pass through.

## Cut with a part

1. On the **Model** tab, add a cutter shape and position it so it extends well outside the hull.
2. With the cutter selected, **Shift**-click the hull.
3. Click **Cut** on the tool shelf and pick a **Mode**.
4. Press **Enter**, or click **Apply**.
5. Check **Keep cutter** before applying if you want to reuse the cutter part on another hull. **Keep cutter** is unchecked by default for **Subtract** and **Union** (removing the cutter automatically) and checked by default for **Pocket**, **Hole**, and **Intersect**—if left checked, delete the cutter afterward so it does not plug the hole.

| Mode | Result |
|---|---|
| **Pocket** | Carves a recess with a floor, or a notch along an edge |
| **Hole** | Punches an opening straight through to the far side |
| **Subtract** | Removes the cutter volume directly from the hull |
| **Intersect** | Keeps only the volume inside both shapes |
| **Union** | Combines both into one part and removes the cutter automatically |

When **Symmetry** is enabled, the opposite side is cut too. **Cut** affects one target part at a time, so if a hole spans two hull parts, keep the cutter enabled and cut the second before deleting it.

![Block with a smaller box set into its top, and the same block after cutting the pocket](../pictures/guide/holes-and-pockets.webp)

## Use a placed shape

Select only the hull and click **Cut** to place a **Rounded box** cutter directly on its surface (switch to **Ellipse** for a round profile). Drag the center handle to slide it along the surface, the arrow to move it in or out, and the rings to tilt it. Type **Width**, **Height**, **Depth**, and **Corner radius** (for **Rounded box**) on the right.

A placed cut can be removed later, but you cannot move or reshape it afterward.

## Change a cut

Select the hull to see its cuts listed under **Cuts** on the right.

- **Move or reshape:** Click the cut's name to enter edit mode on the shape that created it. Press **A** to select all of it and **G** to move it, or edit single faces. Before sliding a centerline cut sideways, turn **Symmetry** off—otherwise it widens or narrows instead. Click the hull (or **Back to Part**) to return.
- **Remove:** Click the bin icon beside the entry, or use **Clear Cuts** to remove all recorded cuts from the part.

While in edit mode on the hull, clicking a wall inside a cut opens it for editing too.

Imported hulls only gain a **Cuts** list after you run **Smooth**, **Flat**, or **Curved** under **Shape** in edit mode. Do that before cutting; earlier cuts can only be reversed with **Ctrl+Z**.

## Shallow recess

You do not need a second shape for a shallow recess in a flat face. In edit mode, select the face, press **I**, and drag the white dot inward. Then select the inner face, click **Push-pull**, and drag the arrow into the hull.
