# Painted textures

Drydock has layers but no brush. Paint in Krita or another image program that saves PNG, and Drydock loads the file whenever you save it there.

Finish the shape first, or the painting won't fit it.

## Paint in another program

1. Select the parts, open the **UV Editor** on the **Surface** tab, click **Unwrap** and choose **Unwrap for Painting**. Every face gets its place on a new texture. Mirrored faces share theirs, so for text or marks on one side, set **Mirror** to **Own texels** in the box that opens.
2. In **Detailing**, click that texture in the list, then **Start Layers**.
3. Click **Layout** in the UV editor and choose **Save UV Layout as Image…**.
4. In Krita, paint on a layer below the outlines. Hide them and export a PNG of the same size.
5. Back in Drydock, click **Add Image Layer**.
6. Save the design. The layer is now a PNG in the `textures` folder beside it. Point at the layer for the file name.

From then on, export over that file, and the ship shows the new version. If you move the design, take the folder along.

## Layers

- **Add Fill Layer:** one color or a gradient over the whole texture.
- **Mask:** shows a layer only at edges, in corners, at a height or on faces you selected. Good for wear and dust.
- **Blend** and **Opacity:** how a layer mixes with those below.

**Source** over the view shows the layers, **Game** the sheet as the game gets it. **Commit** draws the layers onto the sheet, and so does saving.

## Changes on both sides

If a layer changed in both programs, Drydock asks:

- **Use File** loads the version from the other program.
- **Keep Current** keeps Drydock's. The next save writes it to a new file, so open that one in the other program from then on.

## Colors

A picture normally comes in with 256 colors. If soft gradients show bands, choose **Full color** in the import window, for four times the memory.
