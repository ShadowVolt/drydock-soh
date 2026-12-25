# Symmetry and copies

| Wish | Use |
|---|---|
| Both halves of one part alike | **Symmetry**, over the view |
| A part on one side, and its mirror image on the other | **Both Sides**, under **Item** |
| The same, with lettering that reads right | **Object › Mirror Copy** |
| Several copies that change together | **Object › Duplicate Linked**, **Alt+D** |
| Copies that have nothing to do with each other | **Object › Duplicate**, **Shift+D** |
| A row, or a ring around an axis | **Array**, on the tool shelf |
| Several parts that move as one | **Object › Group…**, **Ctrl+G** |

## Symmetry

A new shape across the middle of the ship has **Symmetry** on. What you do to one half also happens on the other.

On a part that stands to one side, **Symmetry** mirrors about the part's own middle, not the ship's. For the other side, use **Both Sides**.

## Both Sides

The other part follows every change and every move. Untick the box and it is deleted. A part that reaches over the middle of the ship can't have one.

## Linked copies

Linked copies share shape and paint, and each keeps its own place. **Object › Unlink** lets a copy go its own way, and it is also needed before **Join**.

**Mirror Copy** makes no link. After a change, delete the copy and make it again.

## Array

Choose **Line** or **Radial**. Tick **Linked** if the copies should change together.

**Radial** turns around the ship's long axis. For another center, put the 3D cursor there and set **Pivot** over the view to **3D Cursor** before you open **Array**.

## Groups

A click takes the whole group. A second click in the same place takes one part of it, and **Esc** leads out again. **Ctrl+Shift+G** takes the group apart.

## Unexpected changes

- **The other half changed:** the halves differed when you turned **Symmetry** on. Drydock then rebuilds one from the other, and the question it asks says which. To choose the half yourself, cancel and use **Symmetrize** on the tool shelf, before you round any edges.
- **An edit wasn't mirrored:** **Array**, **Plates** and **Fillet** ignore **Symmetry**. It also turns itself off when you rotate the part to a slant.
- **Another part changed as well:** the two are linked. Use **Unlink**.
