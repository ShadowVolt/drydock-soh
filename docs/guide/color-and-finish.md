# Color and finish

On the **Surface** tab under **Materials**, select a part and choose a **Color** under **Finish** on the right. To paint single faces instead, enable **Faces** above the viewport first.

Color uses no texture slot and almost no memory, and stays intact when hull geometry changes. Lower **Blend** to let an underlying texture show through, or check **No paint** to clear the color.

## Empire colors

Open the **Theme color** dropdown under **Paint** to pick **Custom color** or tie those faces to an owning empire color: **Exterior primary**, **Exterior secondary**, **Exterior tertiary**, **Interior primary**, **Interior secondary**, or **Interior tertiary**. The row of swatches directly under **Paint** is **Design colors** (reusable custom colors for the design).

## Finish

| Goal | Setting |
|---|---|
| Glass | Set **Opacity** below 100% |
| Always lit (screens, ceilings) | Raise **Self-lit**; at 100%, faces display full color regardless of lighting |
| Soft corner lighting | Use **Glow** to add color from the corners, choose **Target** (**Selected faces** or **Selected corners**), and set **Fade** and **Fade to** to control falloff |
| Sun and lamp specular highlights | Set **Shine** to 100% and adjust **Reflectivity** for strength. Below 100%, **Shine** has no effect |

Use the **Apply Look** dropdown (placeholder **Look…**) to apply preset combinations in one step: **Lamp**, **Light strip**, **Flat color**, **Glass**, or **Animated sign**.

Neither **Self-lit** nor **Glow** illuminates nearby surfaces. See [Light and gravity](light-and-gravity.md) for actual lighting.

## Copy a finish

1. Click the **Eyedropper** on the tool shelf, then click the face you want to sample. Drydock switches to **Materials** and fills the sampled readout at the bottom of **Finish**.
2. Select the target faces.
3. Click **Apply to Selected** to copy the sampled finish, or **Add to Design Colors** to save its color to your **Design colors** swatches.

Use **Select** above the viewport to find every face sharing the same texture, paint, or look.

## Ship lights

For lamps toggled by the ship's light switch, model the lamp as a separate part, switch to **Detailing**, and click **Lens** on the tool shelf.

In the game, all **Light** lenses on a ship share one color, as do all **Beacon** and **Strobe** lenses. Each **Nav** lens keeps an individual color.

For a dynamic mod light attached directly to a part or lens, click **Make Mod Light** beside **Lens** on the **Surface › Detailing** tool shelf. It pre-fills **Color** from face paint and exposes **Range (ft)**, **Behavior**, and **Spot Cone (°)** (`0` for omni point light, `1`–`89` for a spotlight cone). Click **Apply Mod Light** to write the tag, or **Remove Light Tag** to clear it.

## Engine and shield effects

Use **System** to bind faces to a drive, shields, or another system so they show its effect in-game. For FTL drives, weapons, and transporter pads, you can pick a placed [station](stations-and-crew.md) or assign by index (**Number 1**, **Number 2**, and so on) even before placing the station—Drydock notes the missing station. Once tied, adjust **Layout** (**Frame** or **Flat**), **Intensity** (with **Fade** and **Fade to**), **Dim own glow**, and **Preview** (**Off**, **Low**, or **High**).
