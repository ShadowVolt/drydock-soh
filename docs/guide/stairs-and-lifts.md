# Stairs and lifts

On the **Interior** tab in **Layout** mode, click **Stairs and Lifts**, select **Stairs**, **Ramp**, or **Ladder**, click the first floor, and then click the second floor. Press **Page Up** or **Page Down** between clicks if the floors sit on different decks.

Floors can belong to the same room or different rooms. Whenever either floor moves, Drydock rebuilds the steps automatically to keep them aligned.

Inside a room with a ledge, you can also drag the ledge edge downward to turn it into stairs.

Stairs, ramps, and ladders connecting [platforms](rooms.md#platforms) carry dedicated gravity, preventing characters from jumping or drifting off partway up.

## Lift

1. Select **Lift** and click the floor beside a wall at each stop.
2. Press **Enter**.

Drydock places the lift car behind the wall and cuts a doorway at every stop. Because lifts step directly from stop to stop, no vertical shaft is required between decks. Rename stops, add more stops, and adjust car dimensions under **Connections** on the right.

## Crew on lifts

New lifts default to player-only access so crew continue using stairs and ladders. Enable **Crew access** only when crew have no walking route to those decks.

Every lift on a ship shares a single 10-second cooldown between trips, so adding extra lifts does not move crew any faster. Stairs and ladders carry no cooldown and remain usable even after damage. Leave **Crew access** turned off wherever a walking route exists.

## Weightless rooms

Crew cannot climb stairs or ramps inside a room without gravity. Place a ladder instead.
