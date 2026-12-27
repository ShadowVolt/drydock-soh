# Walking problems

The floors and walls you see hold nobody. People move inside an unseen space, the walkable space, and stop where it ends. **View › Show Game Parts** shows it.

Select the room on the **Interior** tab first. The strip under the view names what is wrong with it, often with a button that fixes it. In Preview, **Shift+Enter** takes you out on the spot.

## Stopped in a doorway

The walkable spaces of the two rooms don't meet. Look under **Connections** at the right. If the connection came apart, use the button there, such as **Join** or **Reroute Hallway**. Otherwise remove the door and [add it again](doors-and-windows.md).

## Stopped in the open

- **Furniture:** select what stands there. Under **Collision**, choose **Walk through**.
- **Near the hull:** in a room from a hull part, people stop a short way from the hull. The card says how far.
- **Changed room:** the walkable space no longer fits the walls. Click **Refit Walkable Space**.
- **Stairs or ramp:** delete them and add them again.

## Falling

- **Into the room below:** nothing lies between the two rooms. Move them apart until there is a slab of 1 ft (0.3 m) or more.
- **Off an edge:** under **Edges** on the room's card, set that side to **Held**. A platform's edges are open until you do.
- **Out of the ship:** the room reaches past the hull. Move it in, make the hull larger there, or click **Add Outer Barrier**.

A barrier that belongs to a door or to landing gear stops nobody. Choose **Nothing** under **Belongs to**.

## Floating

A room made from a hull part floats until you choose its gravity. Over a platform, gravity ends at its **Gravity Height**.

In the whole ship, the life support has no gravity or no volume. Choose the [**Life Support Gravity Module**](volumes-and-modules.md#modules) and give **Life support** some volume. In a single room, its [gravity](light-and-gravity.md#gravity) is set to **None**.

## View through a wall or ceiling

Nobody ducks in the game. If a doorway or ceiling is lower than the eyes, the view goes through it. Make it higher. At a wall, the walkable space reaches too far: refit it.

## Doors

- **Doesn't open by itself:** set **Access** to **Automatic** under [Edit Motion…](doors-and-windows.md#door-motion). If it is, its switches are too far from the doorway. Add the door again.
- **Doesn't open at all:** it has no open position. Choose a **Motion** there.
- **Lets people through while shut:** remove it and add it again.
- **Stands in a solid wall:** cut an opening in the wall behind it.

## Ramps

If you jump up at the foot of a ramp, or stand on air beside it, remove the entrance and [build it again](entrances.md).
