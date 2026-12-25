# Color and finish

On the **Surface** tab, in **Materials**, click a part and choose a **Color** under **Finish** at the right. For single faces, turn on **Faces** over the view first.

Color takes no texture slot and next to no memory, and it stays on the faces when the hull changes. Lower **Blend** to let a texture show through, or tick **No paint** to take the color off.

## Empire colors

Choose one of the six under **Theme color**. In the game the faces then show the colors of the owner's empire.

## Finish

| Wish | Setting |
|---|---|
| Glass | **Opacity** below 100% |
| Always lit, such as a screen or a ceiling | **Self-lit**. At 100% the face shows its full color in any light |
| Light on part of a face | **Glow**. It adds its color at the corners, and **Fade** lets it run out |
| Highlight from suns and lamps | **Shine** at 100%, and **Reflectivity** for its strength. Below 100%, **Shine** does nothing |

**Look…** sets several of these at once, for a lamp, a light strip or glass.

Neither **Self-lit** nor **Glow** lights up what is around it, see [Light and gravity](light-and-gravity.md).

## Copy a finish

1. Click the **Eyedropper** on the tool shelf, then the face to copy from.
2. Select the faces that should get it.
3. Click **Apply to Selected**, beside what the eyedropper read.

**Select** over the view finds every face with the same texture, paint or look.

## Ship lights

For lamps that go on and off with the ship's light switch, model the lamp as a part of its own. Select it, switch to **Detailing** and click **Lens**.

The game shows all **Light** lenses of a ship in one color, and the same goes for **Beacon** and **Strobe**. Each **Nav** lens keeps its own.

## Engine and shield effects

**System** ties faces to a drive, the shields or another system, and they show its effect in the game. For FTL drives, weapons and transporter pads, add their [station](stations-and-crew.md) first.
