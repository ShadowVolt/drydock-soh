# Stations and crew

For autonomous crew flight, place a helm, a navigator, and an engineer station, assign one crew berth to each, and lay crew paths connecting them.

1. On the **Interior** tab, switch the viewport toggle to **Furnish**.
2. Click **Station**, choose a station type (or **Screen Only** to place just a console screen), and click a wall or floor. Drydock places the desk, screen, seat, and operator marker together — except for **Medic** and **Transporter**, where operators stand so no seat block is placed.
3. Click **Crew & Passengers**, choose **Berth**, pick a **Kind**, and click the floor.
4. Switch to **Crew** and click **Lay Crew Paths**.

Name every room. Players cannot sit at stations located inside unnamed rooms.

## Stations

| Station | Use | Module |
|---|---|---|
| **Helm** | Pilots the ship (mandatory on every ship) | None |
| **Navigator** | Plots courses | None |
| **Engineer** | Tunes engines and operates the FTL drive | FTL drive (Starships only) |
| **Command** | Lets the captain or an officer issue ship orders | None |
| **Sensors** | Detects and locks onto targets | Included |
| **Shields** | Manages shield strength | Choose one |
| **Fire Control** | Operates one [bay](turrets-and-bays.md) from its [firing point](turrets-and-bays.md#firing-point) | Choose one |
| **Medic** | Treats injured characters | Choose one |
| **Transporter** | Beams characters aboard and off | Choose one |
| **Power Relay** | Bridges power to isolated ship systems | None |

Pick station modules on the **Systems** tab. Sensors, shields, bays, and FTL drives also require [hull volume](volumes-and-modules.md).

## Berths

Each berth reserves a starting spot for one character and carries no built-in furniture.

| Berth | Works at |
|---|---|
| Crew | All stations except Command |
| Officer | Command |
| Troop | Turrets and troop posts |
| Passenger | None |
| Captain | Your personal starting spot |

An officer is optional, but one seated at a command station can execute multi-step ship orders automatically.

Click **Add Berth** on a selected station's panel to place the matching berth right beside it. That crew member spawns already at work and requires no path there.

## Crew paths

In **Crew** mode, the right-hand list pairs every crew member with their station. Unreachable crew appear at the top with the reason they are blocked; click any name to visualize the route.

Once paths exist, **Automatic crew paths** rebuilds them whenever you alter a room, while preserving any paths edited manually.

For troubleshooting, see [Crew problems](crew-problems.md).

## Operator position

Select a station, then drag the operator figure to reposition them or drag the dot in front of them to rotate their facing. Click **Face Screen** to re-align them with the console, or **Add Seat** to spawn a seat block. Replace it with your own chair by deleting the block and placing custom furniture in its spot.

To pair consoles, screens, seats, or turret pieces explicitly, use the **Station link** row in the Inspector. See [Outliner and parts](outliner-and-parts.md).

## Transporter and storage

- **Transporter:** requires a transporter module, a sensor station with allocated sensor volume, and transport pads. Set the pad count on **Systems › Ship** (the **Transporter Pads** footer button on **Volumes and modules** jumps straight there). Limit one transporter per room.
- **Storage:** select a room and configure **Storage** on its card under **Equipment**. Players can access the ship's cargo hold only inside a room marked as **Hold**.

## NPC Crew

For the `immersive-npcs` mod, set a default ambient crew count under **Systems › Ship** with the **NPC Crew** control (**Auto**, or `0` to `120`, where `0` disables ambient ship crew and triggers the zero-crew HUD card in-game). Drydock stores the override as a runtime-hidden `#osm1-x-immersive-npcs-crew-n{count}` marker — updating an existing tagged part in place (preserving any room prefix and sibling tags) or creating a dedicated hidden `Mesh` marker. Choosing **Auto** deletes that marker or strips only the crew tag. See [Mods and Play with Mods](mods.md).
