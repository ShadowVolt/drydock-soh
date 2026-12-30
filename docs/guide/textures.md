# Textures

On the **Surface** tab under **Materials**, select a part (or enable **Faces** and pick individual faces). Click **Add**, then pick **From library…** for built-in game textures, **From file…** for a custom image, or **From clipboard** to paste an image directly. The texture applies to your selection.

To reuse a texture already in the list, drag its row directly onto a face, or select faces, click the row, and click **Apply**. In **Palette**, toggle **Include overlays, effects and paint** to count them alongside textures, and set **Repeat size** for quick rescaling.

Images imported from disk take one of two kinds:

- **Surface** tiles across faces (plating, carpet, fabric).
- **Picture** appears once without tiling (signs, posters, painted sheets).

If a paint color covers up the texture, check **No paint** under **Finish**.

## Size and position

Find these controls under **Finish**, below **Texture**:

- **Repeat size:** Sets the real-world width of one tile on the ship.
- **Mapping:** Picks the projection. **Surface** textures offer **Automatic**, **Keep**, **By facing**, **Box**, **Cylinder**, and **Plane**. **Picture** textures offer **Automatic**, **Keep**, and **Fit**.
- **Detail:** Weights selected faces **High**, **Normal**, or **Low** for unwrap space.
- **Texels:** Switches selected faces between **Shared** (halving memory across mirrors) and **Own** (unique texels per side).

## UV editor

In **Detailing**, the **UV Editor** opens automatically (toggle it with **UV Editor** above the viewport or **Alt+U**). It flattens the selected faces onto the image as connected pieces called islands.

Its command bar provides **Unwrap** (**U**), **Seams** (**Ctrl+E**), **Pack Islands** (**Ctrl+P**), **Weld**, **Snap**, **Align**, **Pin**, and **Unpin**:

1. In edit mode, select edges where the texture can break cleanly (sharp corners or hidden sides), then click **Seams** and **Mark Seam**.
2. Select the faces, click **Unwrap**, and choose **Unwrap**.
3. Position islands over the image using **G**, **R**, and **S**.
4. Use **Pin** (**P**) to lock selected corners across future unwraps, and **Pack Islands** to arrange islands without overlap.

If a pattern breaks between two adjacent faces, select the second face and choose **Continue from Neighbors** in the **Unwrap** menu.

Under **UV view** above the viewport in **Detailing**, five display buttons help inspect coverage: **Only This Texture**, **Checker**, **Density**, **Stretch**, and **Seams**.

## Changes to the shape

Moving points stretches existing textures unless you enable **Correct UVs** first under **Options** in the header. For repeating textures, re-entering **Repeat size** also cleans up stretching.

## Trim sheets

A trim sheet packs several strips—such as wall panels, borders, and rails—into one shared image.

1. In **Detailing**, above the **Textures** list (which provides **New** and **Pack**), click **New** and choose **Trim Sheet…**. To reuse an existing image, select it and click **Use as Trim Sheet** on the texture card (or **Use as Trim Sheet…** in its row context menu).
2. Select the faces, part, or room you want to texture.
3. In the UV editor, choose a strip **Layout** (**Keep proportions** with **Tapering faces**, **Stretch to height**, or **True size**), optionally toggle **Flip**, **Rotate**, or **Skip textured faces**, then click **Map to Best Strips** (with **Try Other Strips** to cycle alternatives and **Select Face Run** to expand along matching faces) or click **Map** beside a specific strip.

See [Blueprint size](blueprint-size.md) for slots and memory limits, [Painted textures](painted-textures.md) for custom artwork, and the [texturing procedure](../texturing.md) for a full-ship workflow.
