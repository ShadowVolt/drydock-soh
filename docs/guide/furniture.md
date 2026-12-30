# Furniture

Switch the **Interior** tab to **Furnish**, click **Furniture**, and pick an item under **Item**. Click in the room to place it, and keep clicking for additional copies. Press **R** to rotate in 15-degree increments, or **Esc** to exit placement.

**Shape** and **Import** follow the same placement workflow. The 8th **Furnish** shelf button, **Mods**, places mod displays, rigged models, and custom mod objects; see [Mods and Play with Mods](mods.md).

## Position

Drag any selected piece to reposition it, including onto walls or tabletops. Moving near nearby objects automatically snaps flush, back-to-back, in line, or at equal spacing. Hold **Ctrl** to bypass snapping for free placement.

Right-hand placement controls:

- **Put on floor**, **Put on wall**, and **Hang from ceiling**
- **Row** and **Ring** to repeat copies (click a wall first to lay out a row along it)
- **Align** and **Space evenly** for multi-selections (alignment follows the first selected piece)
- **Mirror** to flip a piece to the opposite side of the room

Turn on **Keep rotation** to preserve a piece's facing angle while moving it onto another wall or surface.

## Collision

Furniture defaults to walk-through unless you enable collision. Select a piece and pick an option under **Collision**:

- **Solid:** wraps the item in one bounding box. Characters can stand on top of low solid pieces.
- **Exact shape:** tracks the geometry more tightly so characters can pass beneath features like arches.

## Props

Props live in your project library and can be shared across every ship in an open project folder.

1. Copy the desired parts with **Ctrl+C**, then open **File › Prop Library › Open Prop Library**.
2. Paste the parts, keep them selected, and choose **Object › Prop › Make Prop**.
3. Save the library.
4. Return to your ship, open **Furnish › Prop**, and place the prop.

When you edit a prop in the library and save, every placed copy updates automatically; remember to save the ship file too. To include extra parts in an existing prop, select the new parts together with the full prop and run **Update Prop**.

Run **Make Local** in the same menu to unlink a placed instance from the library so you can edit it independently.

## Station blocks

Newly placed stations include simple placeholder blocks for the desk and seat — except **Medic** and **Transporter** stations, which place the desk, screen, and operator marker without a seat block because operators stand. To use a custom desk, place your desk first and click the **Station** directly onto it so the screen moves with the desk. Delete the default seat block and substitute any chair you prefer.
