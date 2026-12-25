# Surface problems

Turn on **As in Game**, among the icons over the view, before you judge light.

## Dark or creased faces

Select the part and choose **Shade Smooth** or **Shade Flat** under **Mesh › Shading**. This mostly happens to imported hulls. For round and sharp edges on a hull built in Drydock, see [Curves and edges](curves-and-edges.md).

Undersides are dark in the game too. To brighten one, raise **Self-lit** under **Finish** on the **Surface** tab.

## Black ceiling

The light in a room comes from above and doesn't reach the ceiling. Select the ceiling and set **Self-lit** to 40% or more.

## Dark floors in a turned room

The game lights everything from the ship's own up, whichever way down is in the room. Select the room and choose **Interior › Bake Room Light**.

## Flicker

Two faces lie in the same place. Move one of them, or delete the one nobody needs. For a flat sign, use a [mark](marks-and-displays.md).

## Stretched or shifted texture

The shape changed after the texture was laid.

- **Repeating texture:** select the faces and type **Repeat size** again, under **Finish**. If it is still distorted, choose another **Mapping**.
- **Painted texture:** unwrap the faces again in the [UV editor](textures.md#uv-editor). The painting then needs adjusting.

## Gaps

Two parts or faces don't quite meet. In edit mode, turn on **Snap** and move the edge of one onto the other. Hull parts can simply reach into each other.

## Blurred picture

- **Too few pixels:** a small picture is spread over a large area. Use a larger one, or a smaller **Repeat size**.
- **Too large a file:** anything above 2048 pixels a side is scaled down. Use several pictures.
- **Bands in a gradient:** the picture has only 256 colors, see [Painted textures](painted-textures.md#colors).
