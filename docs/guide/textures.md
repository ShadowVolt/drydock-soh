# Textures

On the **Surface** tab, in **Materials**, select a part, or turn on **Faces** and select faces. Click **Add** and choose **From library…** for the game's own textures or **From file…** for a picture of yours. It goes on the selected faces.

For a texture already in the list, drag its row onto a face, or select faces, click the row and then **Apply**.

A picture from a file comes in as one of two kinds:

- **Surface** repeats across the faces: plating, carpet, fabric.
- **Picture** is laid once: a sign, a poster, a painted sheet.

If a color hides the texture, tick **No paint** under **Finish**.

## Size and position

Both are under **Finish**, below **Texture**.

- **Repeat size** is the width of one repeat on the ship.
- **Mapping** is the way it is wrapped: **Box** for most parts, **Cylinder** for tubes, **Plane** for one flat side. A **Picture** has **Fit** in their place.

## UV editor

For anything these two can't do, open the **UV Editor** over the view (**Alt+U**). It shows the selected faces laid flat on their picture, in connected pieces called islands.

1. In edit mode, select the edges where the texture may break: sharp corners, hidden sides. Click **Seams**, then **Mark Seam**.
2. Select the faces, click **Unwrap** and choose **Unwrap**.
3. Move the islands over the picture with **G**, **R** and **S**.
4. **Pin** (**P**) holds the selected corners in place in the next unwrap. **Pack Islands** arranges the islands without overlap.

If a pattern breaks between two faces of a part, select the second one and choose **Continue from Neighbors** in the **Unwrap** menu.

**Checker** and **Stretch**, over the view in **Detailing**, show where a texture is distorted.

## Changes to the shape

When you move points, the texture stretches with them, unless you turn on **Correct UVs** first, under **Options** in the header. For a repeating texture, typing **Repeat size** again also helps.

## Trim sheets

A trim sheet is one picture made of strips, such as wall panels, borders and rails, that many faces share.

1. In **Detailing**, click **New** over the list of textures and choose **Trim Sheet…**. For a finished picture, click it in the list and then **Use as Trim Sheet**.
2. Select the faces, a whole part or a room.
3. Click **Map to Best Strips** in the UV editor. Each run of faces gets the strip that fits its height. **Map** beside a strip lays the faces on that one.

For slots and memory see [Blueprint size](blueprint-size.md), for a picture of your own [Painted textures](painted-textures.md), and for the surface of a whole ship the [texturing procedure](../texturing.md).
