# Turrets and bays

A weapon bay operates from a Fire Control station anywhere inside the ship and consumes hull volume. A turret is a modeled exterior gun with a dedicated gunner position and consumes zero hull volume.

## Bay

1. On the **Interior** tab in **Furnish** mode, click **Station**, select **Fire Control**, and place it.
2. On the **Systems** tab, choose the bay's weapon under **Modules** and allocate **Bay** volume.
3. Add a **Sensors** station and allocate **Sensors** volume (bays cannot acquire targets without sensors).
4. For energy bays, allocate enough **Capacitor** volume to power each shot.

One Fire Control station controls one bay. Add a crew berth if you want AI crew to fire it.

The station can sit deep inside the hull. Bay shots—beams and projectiles alike—pass straight through your ship and fire in any direction.

### Firing Point

Shots, muzzle flashes, and sound originate at the bay's firing point, which defaults to the center of the station. To move it, select the turret or weapon station on the **Interior** tab, click **Pick** under **Firing Point**, and click a spot on your ship (such as the tip of an emitter crystal), or type the three coordinates directly.

The point tracks the part you clicked rather than the station. If you delete that part, the firing point stays where it was. Click **At Station** to reset it.

## Turret

1. Model a rotating base and an elevating gun barrel using Mesh or Hull parts, aimed in their resting direction.
2. Select both parts and choose **Moving Parts › Make Turret**.
3. Confirm which part is **Base** and which is **Gun**. Click **Swap Base and Gun** if they are reversed.
4. Check the **Base pivot**, **Gun pivot**, and **Muzzle** markers in the viewport. Drag them directly, or click **Select Base Axis**, **Select Gun Axis**, or **Select Muzzle** and pick an edge or circular end.
5. Click **Make Turret**.
6. Assign the weapon module under **Systems › Modules**.

To reshape a turret later, use **Moving Parts › Detach Base** or **Moving Parts › Detach Gun**, edit the part, and reattach with **Moving Parts › Use as Base** or **Moving Parts › Use as Gun** (inside the open Turret panel, these buttons read **Use Selected as Base** and **Use Selected as Gun**).

![Cylinder turret and barrel showing base pivot, gun pivot, muzzle, and aim rings](../pictures/guide/turrets-and-bays.webp)

## Gunner

Select the turret and choose **Moving Parts › Edit Turret**. Click **Place Gunner**, then click an interior floor (hide obstructing hull parts first if needed). The gunner station can sit far from the gun itself. For an AI gunner, add a troop berth and lay [crew paths](stations-and-crew.md#crew-paths).

When someone mans the turret, the barrel swings to match the gunner's facing direction. Enable **Manned** to preview that angle, and rotate the gunner on the **Interior** tab to adjust it.

## Firing map

On the **Systems** tab, open **Ship** and select the turret. The firing map highlights clear arcs, directions blocked by your own ship, and which parts get in the way.

- Crew gunners engage only targets on the outer side of the base and hold fire when your hull blocks the line of sight. Players can aim freely anywhere.
- Only energy turrets can damage your own ship. Mesh parts never block shots.

To test weapons live, launch a [test fight](test-fight.md).
