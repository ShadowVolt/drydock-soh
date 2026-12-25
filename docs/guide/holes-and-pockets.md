# Holes and pockets

**Cut** takes a shape out of a hull: an intake, a well, a notch, a hole right through.

For windows, doors and ways in, use [Opening](doors-and-windows.md) and [Entrance](entrances.md) on the **Interior** tab. They cut the hull themselves and add what the game needs for people to pass.

## Cut with a part

1. On the **Model** tab, add a shape and move it to where the hole goes. Let it stick well out of the hull.
2. With that shape selected, **Shift**-click the hull.
3. Click **Cut** on the tool shelf and choose a **Mode**.
4. Press **Enter**, or click **Apply**.
5. Click the shape alone and delete it. It stays in the ship after the cut and fills the hole.

| Mode | Result |
|---|---|
| **Pocket** | A recess with a floor, or a notch at an edge |
| **Hole** | An opening through to another side |
| **Intersect** | Only what lies inside both |
| **Union** | Both in one part. The shape is deleted by itself |

With **Symmetry** on, the other side is cut too. **Cut** works on one part at a time, so for a hole through two hulls, cut the second before you delete the shape.

![Block with a smaller box set into its top, and the same block after cutting the pocket](../pictures/guide/holes-and-pockets.webp)

## Use a placed shape

Select only the hull and click **Cut**. A **Rounded box** appears on top of it, and **Ellipse** makes it round. The center slides it along the surface, the arrow moves it in and out, and the rings tilt it. Type **Width**, **Height** and **Depth** at the right.

Such a cut can be removed later, but not moved or reshaped.

## Change a cut

Select the hull. Its cuts are listed at the right, under **Cuts**.

- **Move or reshape:** click the cut's name. You are now in edit mode on the shape that made it. Press **A** to select all of it and **G** to move it, or select single faces. To move a cut sideways that lies on the middle line, turn **Symmetry** off first, or it gets wider or narrower instead. A click on the hull takes you back.
- **Remove:** click the bin beside it.

In edit mode, a click on a wall of the cut opens it as well.

An imported hull gets this list once you have used **Smooth**, **Flat** or **Curved** on it, under **Shape** in edit mode. Do that before you cut. Earlier cuts can only be taken back with **Ctrl+Z**.

## Shallow recess

In a flat face you don't need a second shape. In edit mode, select the face, press **I** and drag the white dot inward. Then select the inner face, click **Push-pull** and drag the arrow into the hull.
