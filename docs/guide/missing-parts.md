# Missing parts

Press **Home** in case the viewport is aimed elsewhere, and turn on **View › Show Game Parts**. Next, search in the **Scene Outliner** on the right—try toggling the **Collections | Rooms** view switcher, and clear any search text or an active **Mods** filter chip. If the part appears in the outliner, one of the settings below is hiding it.

## Part out of sight

- **Hidden:** Press **Alt+H** to reveal all hidden parts (or hidden faces when in edit mode).
- **Local view:** Press **/** to exit local view and show the full ship again.
- **Clipping box:** Press **Alt+B** to clear any active clipping box.
- **Cut by height:** Disable **Floor View** or **Height Cut** in the **View** menu. On the **Interior** tab, when the ship has floors, click **Whole ship** in the floor stepper bar (`▲`, `▼`, **Whole ship**) in the Outliner's **Rooms** view.
- **Game parts:** Walkable spaces, crew paths, and barriers render only while **Show Game Parts** is enabled.
- **As in Game:** This toggle hides designer-only helpers like light bulb icons. Click it again to turn it off.

If the part is absent from the outliner completely, it was deleted. Open **Edit › Undo History…** to step back before the deletion.

## See-through hull

On the **Interior** tab, the hull displays as glass by default. Toggle **Solid Hull** above the viewport to make it opaque.

On the **Surface** tab, **Only This Texture** turns the rest of the ship transparent—click **Show Everything** to restore it. Also check whether **X-Ray** is turned on from any tab.

## Faces visible from one side

Neither Drydock nor OpenShores renders the back side of a face. Enable **Face Orientation** above the viewport: red faces visible from outside point inward. If **Launch** flags an inside-out part, click **Fix** (**Fix This One** or **Fix All**) beside **Flip Faces Outward**.

Thin sheets need faces on both sides, so build them as thin flat boxes instead.

## Part not clickable

- **Locked:** Choose **Object › Show/Hide › Unlock All**.
- **Glass hull:** Clicks pass straight through translucent hull shells (see above).
- **Part of a panel-line hull or linked station set:** A single click selects the whole hull-with-panel-lines or linked station/console/turret assembly (user Collections do not lock 3D clicks together). Double-click to drill into a single part alone; a second single click cycles to the part behind.
