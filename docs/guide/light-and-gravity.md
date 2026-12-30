# Light and gravity

Select any room on the **Interior** tab to view **Light** and **Gravity** controls on the right.

## Brightness

Pick **Bright**, **Dim**, or **Dark**. Players can adjust room brightness during play, and unpowered ships automatically drop every room to its darkest setting.

**Sunlit** admits exterior daylight regardless of ship power. Drydock enables it automatically for rooms with an exterior window.

Toggle **As in Game** above the viewport to preview how the room actually looks under those lighting rules.

## Light from lamps

Glowing surfaces do not cast real light onto nearby geometry inside the game. To fake local lamp glow on walls and furniture:

1. On the **Surface** tab, raise **Self-lit** to 50% or higher on the emitting faces.
2. Select the room and click **Bake Room Light** under **Light**.

Baked lighting barely reads in a Bright room, so **Set rooms to Dim** stays checked by default. Baked light persists even when crew darken the room. Click **Clear Baked Light** to remove it.

## Gravity

| Down | Effect |
|---|---|
| **Ship** | Matches the ship's default downward direction |
| **Room** | Points toward the room's floor (available for tilted rooms) |
| **Outward** | Pulls toward the inner shell of a ring, tube, or ball |
| **Inward** | Pulls around the exterior surface |
| **Floor** | Follows a sloped or twisted floor surface |
| **None** | Weightless (zero-G) |

Changes apply immediately, and **Undo** reverts them. Use **Orientation** to roll the entire room onto its side or upside down.

Hull-part rooms default to **None**. Add [platforms](rooms.md#platforms) inside them to provide gravity zones with configurable **Gravity Height**.

In space, artificial gravity requires the [**Life Support Gravity Module**](volumes-and-modules.md#modules). Without it, everyone aboard floats.

Curved gravity splits walkable geometry into discrete sectors. Exceeding 24 sectors prevents crew from navigating the room. Drag the slider toward **Fewer parts** to bring the count back within limit.

## Part of a room

For multi-piece rooms that need mixed zones, click **Separate Light Area…** or **Separate Gravity Area…**, click the sections you want to split off, press **Enter**, and assign their new settings independently.
