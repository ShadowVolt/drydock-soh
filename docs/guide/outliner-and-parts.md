# Outliner and parts

Drydock shares one unified **Scene Outliner** across **Model** and **Interior**, lets you convert parts between types in place, and supports explicit pairing for stations and turrets.

## Scene Outliner

- **Views:** Switch between **Collections** (logical groups and part hierarchy) and **Rooms** (each room with its walls, floors, furniture, and child parts).
- **Search and filters:** Search by part or room name, use the **Mods** and **Rooms** filter chips to narrow the list, and turn on **Sort by cost** to find heavy parts quickly.
- **Cleaner room rows:** Redundant room names and matching game groups are hidden inside a room's child rows so the list stays readable.

## Room ownership and groups

Each room displays an **Auto** or **Custom** ownership badge depending on whether Drydock manages its inner walls and walkable space automatically.

- **Move parts between rooms:** Drag parts onto a room or onto the exterior in the outliner, or pick a room from the **Room** dropdown in the Inspector.
- **Spot drift:** Turn on **View › Show Game Parts** to see drifted room group names. Child parts whose game group no longer matches their room show an amber group badge and a one-click **Match groups** button.
- **Preserve mod tags:** Renaming a room or reassigning a part updates only the room prefix and leaves trailing `#osd*` and `#osm*` mod tags untouched.

## Interchangeable part types

- **Convert in place:** Use the **Type** row in the Inspector to switch a part between supported types (such as Hull, Mesh, Window, Room, and Station parts) without deleting and rebuilding it.
- **Extract faces:** In edit mode (**Tab**), select faces and extract them into a new part of another type.
- **Shared hull tools:** Topology edits such as **Bevel**, **Loop cut**, **Knife**, **Inset**, **Push-pull**, **Join**, and **Separate** work across both face-list and state-mesh parts.

## Explicit station pairing

Use the **Station Link** row in the Inspector to pair consoles, screens, seats, and turret pieces explicitly. Once paired, moving or editing the station or turret moves its linked parts together predictably instead of guessing by proximity.

See [Rooms](rooms.md) and [Stations and crew](stations-and-crew.md) for how these fit into interior layouts.
