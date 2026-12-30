# Surface problems

Turn on **As in Game** above the viewport before evaluating lighting.

## Dark or creased faces

Enter **Edit mode** (**Tab**), select faces or elements, and choose **Shade Smooth**, **Shade Flat**, **Mark Sharp**, or **Clear Sharp** under **Mesh › Shading**. In **Object mode**, use **Object › Shading › Smooth by Angle…** instead. This issue shows up most often on imported hulls. For smooth versus sharp edges on hulls built inside Drydock, see [Curves and edges](curves-and-edges.md).

Undersides remain dark in OpenShores too. To lift a dark underside, raise **Self-lit** under **Finish** on the **Surface** tab.

## Black ceiling

Room lighting shines downward and does not hit the ceiling. Select the ceiling and raise **Self-lit** to 40% or higher.

## Dark floors in a turned room

OpenShores lights every room from ship-up regardless of the room's orientation. Select the rotated room and run **Interior › Bake Room Light**.

## Flicker

Two faces occupy the exact same plane and fight for depth. Move one slightly or delete the duplicate face. For flat signage or markings, use a [mark](marks-and-displays.md) instead of stacked geometry.

## Stretched or shifted texture

The underlying geometry changed after texturing.

- **Repeating texture:** Select the faces and re-enter **Repeat size** under **Finish**. If distortion remains, try a different **Mapping** mode.
- **Painted texture:** Unwrap the faces again in the [UV editor](textures.md#uv-editor), then adjust your paint to match.

## Gaps

Adjacent parts or faces fall slightly short of meeting. In edit mode, enable **Snap** and pull one edge onto the other. Hull parts can safely overlap each other to seal seams.

## Blurred picture

- **Too few pixels:** A small image is stretched across a large area. Use a higher-resolution image or decrease **Repeat size**.
- **Oversized file:** OpenShores scales down any texture larger than 2048 pixels on a side. Split high-detail artwork across multiple images.
- **Color banding:** Smooth gradients band when an image is limited to 256 colors. See [Painted textures](painted-textures.md#colors) for color-depth options.
