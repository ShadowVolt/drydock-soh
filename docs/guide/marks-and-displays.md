# Marks and displays

For a name or an emblem on the hull, open the **Surface** tab, switch to **Detailing** and click **Mark** on the tool shelf. Choose the **Content**, then click the hull. The preview is green where the mark fits.

| Content | Result |
|---|---|
| **Text** | Your own words, in a font and color you choose |
| **Picture** | A picture from the list of textures, such as an emblem |
| **Game name** | Filled in by the game: ship, empire, captain, berth's occupant, or the empire's flag |

**Shift** and the wheel change the height, **R** rotates it. **Show free areas** lights the places where it fits. On a gently curved hull, tick **Follow curved surface**.

With **Mirror**, the other side gets a mark that reads the right way. Marks follow the hull. To change one, select it and look under **Marks and panel lines** at the right.

## Drawn displays

This is a picture of a screen and never changes.

1. Select the faces of the panel.
2. In **Detailing**, click **New** over the list of textures and choose **Display…**.
3. Choose a **Layout** and a **Style**, and type a **Title** and **Labels**.
4. Tick **Apply to selected faces** and click **Make display**.

## Live displays

Screens with real data are on the **Interior** tab, in **Furnish**:

- **Station:** each comes with the working screen of its post.
- **Crew & Passengers**, **Screen:** alert, mission, air pressure and world map, and the service panels where crew repair a system.

The panel of an FTL drive needs an [engineer station](stations-and-crew.md), that of a weapon a fire control station.

## Mod displays

With the bundled `displays` kit mod (or any display pack or code mod), you can place custom live 2D screens and 3D holograms anywhere on the ship:

- Select a face on the **Surface** tab and choose **Make Mod Display**.
- Or place one directly from **Interior › Furnish › Mods**.

Mod display tags use `#osd2-` or `#osm1-<tag-id>-<kind>` (for example `#osm1-dd-status` for the bundled `displays` mod), and preview live inside Drydock Preview. See [Mods and Play with Mods](mods.md) for byte limits, display ownership, and bundling display packs in `.SoH` files.

## Cost

Marks with the same text share one small two-color picture. A drawn display costs as much as any [picture](blueprint-size.md#pictures).
