# Turrets and bays

A bay is worked from a fire control station anywhere aboard and takes hull volume. A turret is a gun that you model, with a gunner of its own, and takes none.

## Bay

1. On the **Interior** tab, in **Furnish**, click **Station**, choose **Fire Control** and click where it goes.
2. On the **Systems** tab, choose its module under **Modules** and give **Bay** some volume.
3. Add a **Sensors** station and give **Sensors** some volume. Bays can't aim without them.
4. For an energy bay, give **Capacitor** enough volume for a shot.

Each station works one bay. For a crew to fire it, add a crew berth.

The station may stand anywhere, deep inside the hull too. A bay's shots, beams and projectiles alike, pass through your own ship, and it fires to every side.

### Firing Point

A bay's shots, flash and sound start at its firing point, in the middle of the station to begin with. To move it, select the station, click **Pick** under **Firing Point** and click a place on the ship, such as the tip of a crystal. You can also type the three numbers.

The point moves with the part you clicked, not with the station. If that part is deleted, the point stays where it is. **At Station** puts it back.

## Turret

1. Model a base that turns and a gun that tilts, as Mesh or Hull parts. Let the gun point the way it should at rest.
2. Select both and choose **Moving Parts › Turret › Make Turret**.
3. In the panel, check which one is **Base** and which is **Gun**. **Swap Base and Gun** changes them over.
4. Check the dots in the view: **Base pivot**, **Gun pivot** and **Muzzle**. Drag them, or click **Select Base Axis**, **Select Gun Axis** or **Select Muzzle** and then an edge or a round end.
5. Click **Make Turret**.
6. Choose the weapon on the **Systems** tab, under **Modules**.

To change the shape later, use **Detach Base** or **Detach Gun**, then **Use as Base** or **Use as Gun**, all in the same menu.

![Cylinder turret and barrel showing base pivot, gun pivot, muzzle, and aim rings](../pictures/guide/turrets-and-bays.webp)

## Gunner

Select the turret and choose **Moving Parts › Turret › Edit Turret**. Click **Place Gunner**, then a floor inside the ship. Hide the hull parts that are in the way. The gunner can be far from the gun. For a crew gunner, add a troop berth and lay the [crew paths](stations-and-crew.md#crew-paths).

When somebody sits down, the gun turns with them. **Manned** shows where it points then. To change that, rotate the gunner on the **Interior** tab.

## Firing map

On the **Systems** tab, choose **Ship** and select the turret. The map shows where its shots are clear, where they hit the ship, and which parts are in the way.

- Crew fire only at what is on the outer side of the base, and hold fire while your own hull is in the way. A player can aim anywhere.
- Only energy turrets can hit their own ship. Mesh parts stop no shot.

To try it all, start a [test fight](test-fight.md).
