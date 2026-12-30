# Doors and windows

On the **Interior** tab in **Layout** mode, use **Opening** for passages and doors, or **Window** for windows and canopies. Drydock cuts the wall and sets up the passage geometry and crew navigation data automatically.

**Opening** contains:

- **Opening:** an open passage with no door. Clicking a floor away from the walls creates a hatch, which requires a [ladder](stairs-and-lifts.md) to climb through. Floor openings that face space have an exposed edge; enable **Rim Barrier** to stop characters from walking off.
- **Doors** (**Your doors**, **Library**, **This Ship › Select in View**, and **Plain door**): requires another room or the ship exterior on the opposite side. Several door presets are built in, and you can also build custom doors below.

**Window** is its own top-level button on the **Layout** shelf:

- **Wall Window:** cuts through a room wall (and the exterior hull as well when the wall faces outside) or forms a skylight when placed in a ceiling. Window glass tracks the hull surface automatically when you reshape the hull.
- **Canopy Window:** select a hull or mesh part and click **Make Window**, or choose **Loft New Canopy** to draw a new canopy. Configure **Opacity**, **Cut hull**, **Style** (**Flush cutout** or **Raised canopy**), **Keep original**, and **Room**, then fine-tune it later on the **Window** card.

For hull doors that lead outside onto the ground or into space, use [Entrances](entrances.md).

## Size and position

Drag any edge of an opening to resize it, or drag along the wall to reposition it.

For exact numbers, select the room and open **Connections** on the right. Each door, window, and opening exposes **Width**, **Height**, **Distance from left**, and **Height above floor**. Windows also offer **Opacity**, and portals provide **Edit Shape** to reshape the portal mesh in edit mode (**Tab**). Click **Remove Door** to keep the bare opening, or **Remove** to seal the wall again.

Enable **Separate hull size** when a window needs a different width at the outer hull than on the interior wall.

## Custom doors

1. Model the door leaf on the **Model** tab (single part or multiple parts), positioned closed inside the wall where the door belongs.
2. Switch to **Interior**, click **Opening**, and choose **This Ship › Select in View**.
3. Click each part of the door leaf (**Shift**+click additional parts), then press **Enter**.

Drydock cuts the wall and wires the leaf up as a working door. **This Ship › Select in View** also works on existing unlinked doors already placed in a ship.

To reuse a custom door across multiple ships, save it as a [prop](furniture.md#props). It then appears in the **Opening** picker under **Your doors**.

**Plain door** is a simple placeholder.

## Door motion

Select the door on the **Model** tab and choose **Moving Parts › Edit Motion…**.

- **Motion:** pick **Slide**, **Swing**, or **Split**, and configure the direction and travel distance.
- **Access:** for interior doors, choose **Automatic**, **Standard**, **Decor**, or **Decor Automatic**. (Hull doors are set automatically by the game from the voids.)

Run **Moving Parts › Play Door** to preview the full open and close cycle.

If a door misbehaves aboard ship, check [Walking problems](walking-problems.md#doors).
