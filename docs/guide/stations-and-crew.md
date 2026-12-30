# Stations and crew

For a ship that its crew can fly, you need a helm, a navigator and an engineer station, a crew berth for each, and crew paths between them.

1. On the **Interior** tab, choose **Furnish** over the view.
2. Click **Station**, choose a kind and click a wall or the floor. Desk, screen, seat and operator come with it.
3. Click **Crew & Passengers**, choose **Berth**, set the **Kind** and click the floor.
4. Switch to **Crew** and click **Lay Crew Paths**.

Give every room a name. In a room without one, players can't sit down at a station.

## Stations

| Station | Use | Module |
|---|---|---|
| **Helm** | Flies the ship. Every ship needs one | None |
| **Navigator** | Sets the course | None |
| **Engineer** | Keeps the engines in tune, runs the FTL drive | FTL drive, only for a Starship |
| **Command** | The captain or an officer gives orders | None |
| **Sensors** | Finds and locks on to targets | Comes with it |
| **Shields** | Works the shields | Choose one |
| **Fire Control** | Works one [bay](turrets-and-bays.md), from its [firing point](turrets-and-bays.md#firing-point) | Choose one |
| **Medic** | Treats people | Choose one |
| **Transporter** | Beams people in and out | Choose one |
| **Power Relay** | Connects systems that were cut off | None |

Modules are chosen on the **Systems** tab. Sensors, shields, bays and FTL drives need [volume](volumes-and-modules.md) too.

## Berths

A berth is the place where one person starts. It has no furniture of its own.

| Berth | Works at |
|---|---|
| Crew | All stations but Command |
| Officer | Command |
| Troop | Turrets and troop posts |
| Passenger | Nothing |
| Captain | Your own place aboard |

An officer is optional. At a command seat, they can run the ship's orders.

**Add Berth**, on the panel of a selected station, puts the right kind right there. That person starts at work and needs no path there.

## Crew paths

In **Crew**, the list at the right names everybody with their station. Whoever can't get there comes first, with the reason. Click a name to see the way.

Once paths are laid, **Automatic crew paths** lays them again when you change a room. Paths laid by hand stay as they are.

More in [Crew problems](crew-problems.md).

## Operator position

Select the station. Drag the figure to move the operator, or the dot in front of them to rotate them. **Face Screen** turns them back to the screen, and **Add Seat** puts a block under them. To use a seat of your own, delete the block and put yours there.

To tie consoles, screens, seats, or turret pieces together explicitly, use the **Station Link** row in the Inspector. See [Outliner and parts](outliner-and-parts.md).

## Transporter and storage

- **Transporter:** it needs its module, a sensor station with sensor volume, and pads. Set the number of pads on the **Systems** tab, with the station selected. One room can hold only one.
- **Storage:** select the room and set **Storage** on its card, under **Equipment**. Players can open the cargo hold only in a room that is set to **Hold**.
