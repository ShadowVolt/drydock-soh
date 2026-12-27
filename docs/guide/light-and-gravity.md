# Light and gravity

Select a room on the **Interior** tab. **Light** and **Gravity** are at the right.

## Brightness

Choose **Bright**, **Dim** or **Dark**. People can change it in play. Without power every room is at its darkest.

**Sunlit** lets in the light from outside, with or without power. Drydock turns it on in rooms with a window to the outside.

**As in Game**, over the view, shows the result.

## Light from lamps

In the game a glowing face doesn't light what is around it. Drydock can add that light to the walls and furniture:

1. On the **Surface** tab, set **Self-lit** to 50% or more on the faces that are to give light.
2. Select the room, and under **Light** click **Bake Room Light**.

Baked light hardly shows in a Bright room, so **Set rooms to Dim** is ticked. It stays on when the crew turn the room dark. **Clear Baked Light** takes it off.

## Gravity

| Down | Effect |
|---|---|
| **Ship** | As in the rest of the ship |
| **Room** | Toward the room's own floor. Offered for a tilted room |
| **Outward** | People walk on the inside of a ring, tube or ball |
| **Inward** | People walk around the outside |
| **Floor** | Follows a floor that slopes or twists |
| **None** | People float |

A choice takes effect at once, and **Undo** takes it back. **Orientation** lays the whole room on its side or upside down.

A room made from a hull part starts with **None**. For floors inside it, add [platforms](rooms.md#platforms). Each has its own gravity, and a **Gravity Height** where its room floats or pulls another way.

In space, this needs the [**Life Support Gravity Module**](volumes-and-modules.md#modules). Without it everyone floats.

Curved gravity divides the walkable space into parts. With more than 24, crew can no longer use the room. The slider toward **Fewer parts** lowers the number.

## Part of a room

In a room of several pieces click **Separate Light Area…** or **Separate Gravity Area…**, click the pieces and press **Enter**. Then choose what is different there.
