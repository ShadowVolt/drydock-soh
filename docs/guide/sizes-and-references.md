# Sizes and reference images

Type a number during any move to enter an exact distance: **G**, **X**, **2**, **Enter** shifts the selection 2 m to starboard (or 2 ft if the app uses feet). After **E**, the number sets the new segment's length. After **S**, it acts as a multiplier (**2** doubles size).

## Exact size and place

With one part selected in object mode, **Item** shows **Location**, **Move**, **Rotate Z**, **Facing** (for single-facing parts), and **Width**, **Length**, and **Height** (scaling from the part's center). Click **Apply** to commit edits made across the rows together, or press **Enter** inside a single field.

In edit mode, the same panel displays **Point** (for one selected point) or **Median** (for multiple points) along with **Move**, so you can position vertices or faces exactly.

## Snapping

Hold **Ctrl** during a move to snap—**Grid Step** is the default target. Use the **Snap** button above the viewport (shown as **Snap: Off** or **Snap: `<target>`**) to toggle targets between **Grid Step**, **Point**, **Edge**, and **Face** when aligning one part flush against another. Under **Snap With**, pick **Closest Point** or **Pivot**. Press **Shift+Tab** to keep snapping always on; holding **Ctrl** then temporarily disables it.

## Pivot and orientation

Two menus beside **Snap** control how **G**, **R**, and **S** transform your selection:

- **Pivot:** **Median Point**, **Individual Origins**, **3D Cursor**, or **Active Element**.
- **Orientation:** **Global** (world axes), **Local** (stored per-part frames, such as a turned linked copy's axes), or **Normal** (Z out of selected faces in edit mode; same as **Local** in object mode).

## Measure

Click **Measure** on the tool shelf, then click two points (hold **Ctrl** to snap to corners and edges). A third click reports the angle between them.

## Reference images

On the **Model** tab, open **References** on the right.

1. Select the **View** matching your drawing (**Front**, **Back**, **Left**, **Right**, **Top**, **Bottom**, or **Custom**), then click **Add Image…**—or click **Add from link…** to download HTTPS image URLs after approving them.
2. Click **Set scale…**, pick two points separated by a known distance, and enter that value. Larger spans reduce measurement error.
3. Repeat for the remaining views.
4. Drag each image with **G** until bow and stern line up between the side and top views, and width matches between the top and front views. Use **Align to view** to turn the selected image toward the camera, and adjust **Width** and **Opacity** directly in the panel.
5. Lock the images so you cannot accidentally select them while modeling.

Use **Annotate** and **Eraser** on the tool shelf to draw or remove reference sketches directly over visible reference images.

Set references up before you start building. Drawings of the same ship often disagree slightly, so decide early which view takes priority.

Because reference images sit along the center planes, the hull hides them as it grows. Toggle **X-Ray** above the viewport to view them right through the geometry.

## 3D cursor

New shapes, loft forms, and imported models appear at the 3D cursor. **Shift**-right-click places the cursor on the surface beneath the pointer. Press **Shift+S** to open its menu: choose **Cursor to Selected** for the center of a part or selected points, or **Cursor to World Origin** to reset it to the center of the ship.
