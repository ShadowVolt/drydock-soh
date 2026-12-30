# Painted textures

Drydock manages texture layers without a brush tool. Paint in Krita or another image editor that exports PNG; Drydock reloads the image automatically whenever you save.

Finish your geometry first—changing the hull afterward can pull the painted details out of alignment.

## Paint in another program

1. Select the parts, open the **UV Editor** on the **Surface** tab, click **Unwrap**, and pick **Unwrap for Painting**. It runs immediately and opens the floating **Adjust** panel. Every face receives space on a new texture; mirrored faces share texels by default, so switch **Mirror** from **Share texels** to **Own texels** (and tune **Density**) if you plan to paint asymmetric text or markings, then click **Done**.
2. In **Detailing**, select that new texture in the list and click **Start Layers**.
3. In the UV editor, open **Layout** and choose **Save UV Layout as Image…** (or **Save UV Layout with Picture…** to include the texture beneath the lines).
4. In Krita, paint on a layer beneath the outline guide, hide the guide layer, and export a PNG at the same dimensions.
5. Back in Drydock, click **Add Image Layer**.
6. Save the design. Drydock writes the layer as a PNG in the `textures` folder beside your design file (hover over the layer to see the exact filename).

After that, exporting over the same PNG updates the ship live. Keep the `textures` folder alongside the design when moving files.

## Layers

- **Add Fill Layer:** Adds a solid color or gradient across the full texture.
- **Mask:** Limits a layer using rules—**Outer edges**, **Inner corners**, **Height**, **Facing**, or **Selected faces**—plus **Rough borders** to break up straight mask edges.
- **Blend** and **Opacity:** Control how each layer composites over the layers beneath it.

Switch above the viewport between **Source** (live layers) and **Game** (the flattened sheet exported for the game). Click **Commit** to flatten layers onto the sheet; saving commits them automatically too.

## Changes on both sides

If a layer changes in both Drydock and your image editor, Drydock asks how to resolve it:

- **Use File** loads the version from disk.
- **Resample File** resamples the file from disk when its image dimensions changed.
- **Keep Current** retains Drydock's version and saves it under a new filename—open that new file in your image editor afterward.

## Colors

Imported images default to 256 colors (indexed). If soft gradients show visible banding, select **Full color** in the import dialog—at four times the memory cost.
