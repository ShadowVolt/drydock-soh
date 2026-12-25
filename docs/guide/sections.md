# Sections

**Loft** builds a part, called a form, from sections: outlines that follow each other along its length. You can still change them later. It suits nacelles, tanks, tubes and long bodies whose outline changes along the way. For a hull with a few flat sides, a box and [segments](hull-shape.md#segments) are quicker.

## New form

1. On the **Model** tab, outside edit mode, click **Loft** on the tool shelf. A block appears at the 3D cursor.
2. Choose **Block**, **Ellipse** or **Rounded Box**.
3. Choose the **Direction** in which the sections follow each other. **Bow to Stern** fits a body, **Center to Side** a pylon.

Beside the view you see the form from the side, and below it the section in hand.

## Sections

- **Shape:** drag a corner. Drag an edge to add a corner there. **Radius** rounds the selected one.
- **Position:** in the side drawing, drag a section's line along the form.
- **Add:** pull the dot between two sections. **Add End Section** makes the form longer.

**Scope** sets how far a dragged corner reaches: **This Section**, **Nearby** or **All**.

Under **Form** at the right, **Smooth** runs the hull through the sections in a curve instead of straight stretches. **Symmetry** keeps the halves of each section alike. For a second nacelle across the ship, move the form off the middle and tick [**Both Sides**](symmetry-and-copies.md).

![Round loft form with four sections beside its side outline and section editor](../pictures/guide/sections.webp)

## Attached parts

Plates, ribs and other small parts that touch the form go along when you change it. If one shouldn't, select it and set **Attached to** to **Nothing**.

## Shaping by hand

Finish the sections before you change a form in edit mode, because that locks them. **Restore Sections** unlocks them, but everything you shaped by hand is lost. Cuts, doors and windows stay.
