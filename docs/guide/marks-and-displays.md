# Marks and displays

To add a name or emblem to the hull, open the **Surface** tab, switch to **Detailing**, and click **Mark** on the tool shelf. Pick the **Content** type and click the hull—the preview highlights green wherever the mark fits.

| Content | Result |
|---|---|
| **Text** | Custom text rendered in the font and color you choose |
| **Picture** | An image already in the texture list, such as an emblem |
| **Decal** | Places a sheet or artwork directly as a decal on the hull |
| **Game name** | Dynamic in-game text or artwork: **Spacecraft name**, **Empire name**, **Captain's name**, **Berth name**, or **Empire flag** |

Hold **Shift** and scroll the mouse wheel to resize the height, and press **R** to rotate. Toggle **Show free areas** to light up valid placement spots, and check **Follow curved surface** on gently curving hulls.

Enable **Mirror** to place a readable copy on the opposite side. Marks track hull changes; select one to adjust it under **Marks and panel lines** on the right.

## Drawn displays

Drawn displays bake a static screen graphic onto a panel and never update in-game.

1. Select the panel faces.
2. Under **Surface › Detailing**, click **New** above **Textures** (its menu holds **Texture from File…**, **Trim Sheet…**, **Display…**, **Text…**, **Display Style…**, and **Design Color…**) and choose **Display…**.
3. Pick a **Layout** and **Style**, then enter a **Title** and **Labels**.
4. Check **Apply to selected faces** and click **Make display**.

## Live displays

Working screens that show real game data live under **Interior › Furnish**:

- **Station:** Includes the live control screen tied to that post.
- **Crew & Passengers**, **Screen:** Alert, mission, air pressure, and world map displays, plus system service panels where crew perform repairs.

An FTL drive panel requires an [engineer station](stations-and-crew.md); a weapon panel requires a fire control station.

## Mod displays

With the bundled `displays` kit mod (or any display pack or code mod), you can place custom live 2D **Panel** screens and 3D **Hologram** displays anywhere on the ship:

- Select a part or face, switch to **Surface › Detailing**, and click **Make Mod Display** inside the right-hand **Marks and panel lines** group (it is not in **Materials** and not on the tool shelf).
- Set **Display**, **Look**, **High Contrast**, **Scale (%)**, **Rise Up (+Z)**, and **Base Color**, then click **Flat Paint + Glow & Apply Display** (single undo step) or **Apply Display Tag Only**. For multi-face parts, **Extract Face to Display Part** separates your selected faces first; **Remove Display Tag** clears the tag.
- To place a ready-made mod object, rigged `.osmm` v2 model (with `.osma` clips), or light instead, use **Interior › Furnish › Mods**, **Model › Shift+A › Mod Object…**, or **Make Mod Light** on the **Surface › Detailing** tool shelf.

Mod display tags use `#osd1-<kind>`, `#osd2-<kind>`, or `#osm1-<tag-id>-<kind>` (for example `#osm1-dd-status` for the bundled `displays` mod) and preview live inside Drydock Preview. See [Mods and Play with Mods](mods.md) for byte limits, display ownership, and bundling display packs inside `.SoH` files.

## Cost

Marks sharing identical text reuse a single small two-color image. A drawn display costs the same memory as any [picture](blueprint-size.md#pictures).
