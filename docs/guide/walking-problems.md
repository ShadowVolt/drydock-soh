# Walking problems

Visible floors and walls do not block movement. Characters move inside an invisible walkable space and stop at its boundary. Turn on **View › Show Game Parts** to inspect it.

On the **Interior** tab, select the problem room. The status strip beneath the viewport names the issue and often provides a one-click fix. In Preview, press **Shift+Enter** to exit right where you are standing.

## Stopped in a doorway

The walkable spaces of the two rooms do not connect. Check **Connections** on the right panel and click **Join** or **Reroute Hallway** if they drifted apart. If that does not fix it, delete the door and [add it again](doors-and-windows.md).

## Stopped in the open

- **Furniture:** Select the blocking item and set **Collision** to **Walk through**.
- **Near the hull:** Inside rooms generated from a hull part, movement stops a short margin away from the hull. The room card shows the exact offset.
- **Reshaped room:** The walkable space no longer matches the updated walls. Click **Refit Walkable Space**.
- **Stairs or ramp:** Delete and place them again.

## Falling

- **Into the room below:** No solid slab separates the floors. Space the rooms apart until the slab is at least 1 ft (0.3 m) thick.
- **Off an edge:** Under **Edges** on the room's card, change that side to **Held**. Platform edges start open until you lock them.
- **Out of the ship:** The room reaches past the hull shell. Pull it inward, expand the hull there, or click **Add Outer Barrier**.

Barriers assigned to a door or landing gear never stop movement. Change **Belongs to** to **Nothing** for solid containment.

## Floating

Hull-derived rooms stay zero-G until you assign gravity. Above a platform, gravity stops at its **Gravity Height**.

If the whole ship floats, life support lacks either gravity or volume. Select the [Life Support Gravity Module](volumes-and-modules.md#modules) and allocate volume to **Life support**. If only one room floats, verify its [gravity](light-and-gravity.md#gravity) is not set to **None**.

## View through a wall or ceiling

Characters cannot duck in OpenShores. Any doorway or ceiling lower than eye height causes the camera to clip through it, so raise the clearance. If the camera clips into a wall, refit the walkable space.

## Doors

- **Won't open automatically:** Set **Access** to **Automatic** under [Edit Motion…](doors-and-windows.md#door-motion). If it is already automatic, its switches sit too far from the doorway—delete and add the door again.
- **Won't open at all:** No open position is configured. Choose a **Motion** under **Edit Motion…**.
- **Walks through while closed:** Delete the door and add it again.
- **Blocked by a solid wall:** Cut an opening in the wall behind the door.

## Ramps

If you hop upward at the foot of a ramp or stand on empty air next to it, remove the entrance and [build it again](entrances.md).
