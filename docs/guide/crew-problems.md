# Crew problems

On the **Interior** tab, open **Crew**. The right-hand list identifies every crew member who cannot reach a station and explains why. Start by clicking **Lay Crew Paths**.

If the problem persists, click the crew member's name to highlight where the route breaks. Use **Test Route** to check navigation between any two points.

In Preview, press **F4** to open the crew list along with each blocker. Select an entry and press **Enter** to jump directly to that spot in your design.

## Crew stand still

- **No power:** Most crew remain idle without power. Press **P** in Preview to power up.
- **Landed:** Crew will not start the ship unprompted. Switch power on or issue a takeoff order.
- **Room closed to crew:** Open the room's card, expand **Crew Access**, and set **Used by** to **Crew and players** (instead of **Players only**).

## Empty station

- You have too few berths, or berths of the wrong [kind](stations-and-crew.md#berths).
- You are currently occupying a station of the same type; crew leave it to you.
- Crew fill the nearest free station first, leaving the farthest empty when berths run short. Select that station and click **Add Berth**.

## Stopped on the way

- **At a door:** The crew path is not linked to that door, so it stays closed. Click **Lay Crew Paths** again.
- **In a room:** A solid object blocks the route. Move it aside or change its **Collision** setting to **Walk through**.
- **Just before the seat:** Crew pause for two minutes when the path ends in a different room than the seat. Move the seat inside the same room or lay crew paths again.

## Waiting at a lift

All lifts on a ship share a single 10-second cooldown between trips. Add stairs or a ladder instead of extra lifts. If crew ignore a lift altogether, check **Crew access** on its card.

## Wrong position

Select the station and run **Face Screen**, **Add Seat**, or **Move to Floor**.

## Crew don't fire

- Neither you nor an officer is aboard.
- Sensors are off, or the target is out of range.
- The turret arc cannot reach the target. Check its [firing map](turrets-and-bays.md#firing-map).
- **Crew fire** is disabled in Preview. Open the **Fight** panel (**F6**) to see why each gun is holding fire.
