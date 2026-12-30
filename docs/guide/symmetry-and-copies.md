# Symmetry and copies

| Goal | Tool |
|---|---|
| Keep both halves of one part identical | **Symmetry** (above the viewport) |
| Mirror a part across the ship's centerline | **Both Sides** (under **Item**) |
| Mirror a part across the ship with readable lettering | **Object › Mirror Copy** |
| Create copies that update together | **Object › Duplicate Linked** (**Alt+D**) |
| Create independent copies | **Object › Duplicate** (**Shift+D**) |
| Build a row or radial ring | **Array** (tool shelf) |
| Move multiple parts as one unit | **Object › Group…** (**Ctrl+G** or **Shift+G**) |

## Symmetry

New shapes placed across the ship's centerline start with **Symmetry** turned on, so edits on one half mirror onto the other. Use the **X**, **Y**, and **Z** axis buttons beside **Symmetry** in the viewport header to mirror across width, length, or height—not just port and starboard.

On an off-center part, **Symmetry** mirrors across that part's local center instead of the ship's centerline. To duplicate across the ship, use **Both Sides**.

## Both Sides

The mirrored counterpart tracks every edit and move automatically. Clear the checkbox to delete the mirror. Parts that already cross the ship's centerline cannot enable **Both Sides**.

## Linked copies

Linked copies share geometry and paint while keeping independent positions and rotations. Choose **Object › Unlink** to make a copy independent; you also need to unlink before running **Join**.

**Mirror Copy** does not stay linked. After changing the original, delete the mirrored copy and create it again.

## Array

Choose **Line** or **Radial**, and check **Linked** if you want edits to propagate across copies.

**Radial** spins copies around the ship's long axis. To orbit around a different center, place the 3D cursor there and switch **Pivot** above the viewport to **3D Cursor** before opening **Array**.

## Groups

Clicking a grouped part selects the whole group. Click the same spot a second time to select just one part inside it, and press **Esc** to step back out. Press **Ctrl+Shift+G** to ungroup.

## Unexpected changes

- **The opposite half changed:** The two halves did not match when you turned **Symmetry** on, so Drydock rebuilt one side from the other (the confirmation prompt says which). To pick which half wins, cancel and run **Symmetrize** on the tool shelf before rounding any edges.
- **An edit did not mirror:** **Array**, **Plates**, **Fillet**, **Conform to surface**, and **Symmetrize** ignore live **Symmetry**. Tilting a part to an angle also turns **Symmetry** off automatically.
- **Another part changed too:** The parts are linked. Run **Unlink** to separate them.
