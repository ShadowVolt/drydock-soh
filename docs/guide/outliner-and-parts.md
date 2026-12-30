# Outliner and parts

Drydock provides a single unified **Scene Outliner** shared across **Model** and **Interior**, supports in-place part type conversion, and lets you pair stations and turrets explicitly.

## Scene Outliner

- **Views:** Use the **Collections | Rooms** pill toggle to switch between **Collections** (logical groups and part hierarchy) and **Rooms** (each room grouped with its walls, floors, furniture, and child parts).
- **Search and filters:** Filter by part or room name, and narrow results with the **Mods** filter chip. In **Interior** workspace **Rooms** view, enable **Sort by cost** to sort rooms by memory cost.
- **Readable room rows:** Drydock hides redundant room names and matching game group labels on a room's child rows so long lists stay clean.

## Room ownership and groups

Expanded room rows show an **Auto** or **Custom** badge on owned child part rows (such as inner walls, walkable space, and lights) indicating whether Drydock manages them automatically. The Room Inspector card header shows a **Parametric**, **Edited Mesh**, or **Custom Mesh** badge for the room itself.

- **Move parts between rooms:** Drag a part onto a room or onto the exterior in the outliner, or pick a room from the **Room** dropdown in the Inspector.
- **Spot drift:** Child parts whose game group no longer matches their room show an amber mismatch badge (`Group: <x>` or `No group`) and the room row shows a one-click **Match groups** button even with game parts hidden. Turn on **View › Show Game Parts** to reveal hidden game parts (walkable space, barriers, and paths) as well as a room row's own `Group: <name>` badge when its game group drifted from its display name.
- **Keep mod tags intact:** Renaming a room or reassigning a part updates only the room prefix, leaving trailing `#osd*` and `#osm*` mod tags untouched.

## Interchangeable part types

- **Convert in place:** Change the **Type** row in the Inspector to convert a part between Spacecraft-legal part types across eight categories (Structure, Lights, Voids & Barriers, Stations & Consoles, Screens & Signs, Berths & Spots, Moving Parts, and Paths) without deleting and rebuilding it. When converting a multi-face part to a quad-based type, choose **Fit to single quad** or **Add front quad**.
- **Extract faces:** In edit mode (**Tab**) on a face-list part, when your selection forms a single convex quad (one quad, or two coplanar triangles sharing a diagonal), click **Make Face into Part…** to extract it into a quad part type.
- **Shared hull tools:** Topology operations such as **Bevel**, **Loop Cut**, **Knife**, **Inset**, **Push-Pull**, and **Separate** work across both face-list and state-mesh parts. **Join** (**Ctrl+J**) in the app UI is limited to Hull and Mesh (face-list) parts.

## Primitives, station pairing, and mod behaviors

- **Parametric primitives:** Selecting a single unedited primitive shows a **Parametric** card in the Inspector with live dimension fields, **Edit Shape**, and **Convert to Loft**.
- **Station link:** Use the contextual **Station link** row in the Inspector to pair consoles, screens, seats, and turret pieces. When one anchor and one or more other parts are selected, click **Attach to** `<name>`; on an attached part, the row shows its anchor and a **Detach** button.
- **Mod Behaviors:** Selecting a single part also exposes the **Mod Behaviors** section for editing mod tags and behaviors.

See [Rooms](rooms.md) and [Stations and crew](stations-and-crew.md) for how these fit into interior layouts.
