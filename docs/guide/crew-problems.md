# Crew problems

On the **Interior** tab, switch to **Crew**. The list at the right shows who can't get to their station, and why. Click **Lay Crew Paths** first.

If that doesn't help, click the person's name to see where the way breaks. **Test Route** does the same between any two places.

In Preview, **F4** opens the crew list, with what stopped each person. Choose one and press **Enter** to see the place in the design.

## Crew stand still

- **No power:** without it, most of the crew do nothing. In Preview, **P** turns it on.
- **Landed:** the crew don't start the ship unasked. Turn the power on, or order them to take off.
- **Room closed to them:** set **Crew Access** on the room's card to **Crew and players**.

## Empty station

- There are too few berths, or berths of the wrong [kind](stations-and-crew.md#berths).
- You are at a station of the same kind. The crew leave it to you.
- Everyone takes the nearest free station, so with too few berths the farthest stays empty. Select it and click **Add Berth**.

## Stopped on the way

- **At a door:** their path isn't tied to it, so it stays shut. Lay the paths again.
- **In a room:** something solid is in the way. Move it, or set its **Collision** to **Walk through**.
- **Before the seat:** they wait two minutes, because the path ends in another room than the seat. Move the seat, or lay the paths again.

## Waiting at a lift

All lifts of a ship share one wait of 10 seconds between moves, so add stairs or a ladder, not a second lift. If the crew never use the lift, tick **Crew access** on its card.

## Wrong position

Select the station and use **Face Screen**, **Add Seat** or **Move to Floor**.

## Crew don't fire

- Neither you nor an officer is aboard.
- The sensors are off, or the target is too far away.
- The turret can't reach the target. See its [firing map](turrets-and-bays.md#firing-map).
- In Preview, **Crew fire** is off. The **Fight** panel (**F6**) gives the reason for each gun.
