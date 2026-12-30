# Rooms

Switch to the **Interior** tab, set the viewport toggle to **Layout**, and drag from corner to corner to draw a room. Once it exists, hover over a wall, floor, or edge and drag to reshape it. The status hint in the lower-left corner previews what the drag will produce.

A new room starts inside whatever sits under your cursor: on a visible floor if one is there, or halfway up inside the room or hull part beneath the pointer. That target highlights with its name. Press **T** to cycle to the part behind it, and type a number while dragging if you want an exact height.

Default dimensions for new rooms, hallways, and doors come from the **Player size** controls on the right when nothing is selected.

## Room shape

| Drag | Result |
|---|---|
| Wall, outward | Adds a bay, or turns into a hallway once pulled farther than its width; opens automatically into any room it touches |
| Wall, inward | Creates a raised floor, or a ledge you can walk under when dragged above head height; inside weightless rooms, curved walls, or hull-part rooms, creates a [platform](#platforms) |
| Hallway mouth or opening bottom, inward | Creates a platform matching the opening width in those same room types |
| Wall you clicked first | Slides the entire wall |
| Ceiling | Adjusts room height |
| Floor edge, up or down | Builds a slope |
| Corner of a selected room | Moves the corner |
| End of a hallway | Changes length (drag upward first to climb) |
| Middle of a hallway | Adds a bend |
| Vertical edge at a hallway end | Attaches a new room |

If a drag picks the wrong operation, open **Shape** on the right and pick a different option next to **Change to**. Type a value while dragging for exact measurements.

Press **Tab** to open the selected room in edit mode, just like a hull part.

![Plain room on the Interior tab with a bay on one wall and a hallway on another](../pictures/guide/rooms.webp)

## Other shapes

Click **Room** on the shelf to choose another layout tool:

- **Box:** drag out a rectangular room from corner to corner.
- **Round**, **Dome**, and **Ball:** click to place the room. Inside a ball, characters can walk around the entire interior surface.
- **By Corners:** click each floor corner in sequence, then press **Enter**.
- **From Model:** click a closed hull part to turn its entire interior into a room. See [Rooms from hull parts](#rooms-from-hull-parts). For rooms built from custom or imported parts, **Shift**+click the parts and click **Create Room**.
- **Hull Interior:** encloses the open space surrounded by multiple hull parts as a single room. When creating the room, choose **Use Hull Walls** (uses the hull's own inner faces directly, taking exterior lighting), **Add Inner Walls** (copies those faces as room walls, taking room lighting), or **Create Room Without Walls**.

You can also click the top-level **Hallway** button on the shelf to draw a hallway directly.

## Rooms from hull parts

Model a cupola, pod, or fairing on the **Model** tab, then run **From Model** on it. Characters can move all the way out to the hull shell and float by default until you assign a **Gravity** mode.

No visible interior mesh is added automatically, so looking outward shows space straight through the hull. Toggle the **Add Inner Walls** checkbox on the room's **Shape** card to copy the inner hull faces as room walls. The room card reports how close to the hull characters stop.

A hull-part room stays bound to its parent hull part: move or reshape that part on the **Model** tab and the room follows. Pull its walls outward to add hallways or inward to add platforms, and place doors or windows the same way you do in any other room.

**From Model** rejects parts that are not closed, are too narrow for a character, or exceed complexity limits. Draw a standard room inside instead.

Older hull-part rooms keep their original bounds until you click **Refit Walkable Space** to expand them to the full interior.

## Editing room parts and walkable space

- **Step inside a room:** sets a persistent selection scope (**Inside** `<room>`) so clicks select owned parts inside that room without visually hiding surrounding decks. Press **Esc** or click outside to exit.
- **Edit walkable space directly:** click **Edit Walkable Space** on a filled hull-part room's **Shape** card (or select its `RoomVoid` and press **Tab**) to open edit mode on the walkable-space mesh. Selecting a `RoomVoid` in **Object mode** shows 3D face-center and vertex drag grips directly in the viewport.
- **Manage room ownership:** **Detach from Room** appears on a selected room-owned mesh, while **Regenerate Inner Walls** (for filled hull-part rooms) and **Generate Inner Walls from Hull** (for other tracked rooms) live on the room's **Shape** card. See [Outliner and parts](outliner-and-parts.md) for **Auto** and **Custom** badges, **Room** dropdown reassignment, and **Match groups**.
- **Safer room deletion:** deleting a room that owns inner walls or custom parts prompts **Delete Room & Parts**, **Delete Room Only (Keep Meshes)**, or **Cancel**. You can also delete selected rooms from the Outliner's **Rooms** view in **Model** mode; to rename a room, use the **Interior** tab.

## Platforms

A platform is a separate floor inside a room with independent gravity, letting characters float around it while walking normally on top.

Pull one inward from a wall, or click **Platform** on the shelf:

- **Box:** drag out a rectangular platform.
- **By Corners:** click the corners and press **Enter**.
- **Whole Floor:** click at the desired height to span the room walls or hull shell all the way around.

In the outliner, each platform is nested beneath its parent room. Move, rotate, and reshape it like any room, or flip it upside down to serve as the floor of an inverted dome.

Platform card settings:

- **Gravity Height:** **Jump Out** keeps the field low enough to jump clear, **Full Height** extends up to the ceiling, or type an exact height. Note that the game's default human cannot jump out at any height setting.
- **Edges:** defaults to **Open** so characters can step off. **Held** adds an invisible barrier along the perimeter. Standard rooms include **Edges** too.

Stairs, ramps, and ladders linking platforms carry dedicated gravity so characters stay anchored while climbing.

## Niches and recesses

Switch to **Furnish**, click **Shape**, and position a shape overlapping the room wall. Select the shape and click **Cut Out of** followed by the room name. The recess is carved into the room and the temporary shape is removed.

## Position and copies

Select a room from the right-hand list. Rooms generated from a hull part move only when you move that hull part. For standard rooms:

- Press **G** to move and **R** to rotate the room along with everything inside it. Connected hallways stretch automatically.
- Press **Shift+D** to duplicate a room, or **Alt+D** to create a linked duplicate whose edits propagate both ways.
- Enable **Mirror Rooms** above the viewport to mirror every room you draw or reshape onto the opposite side of the ship.

## Join, merge and split

Select two rooms (**Shift**+click the second) and open the **Interior** menu. **Join Rooms** connects them with a door, open archway, or hallway. **Merge Rooms** combines them into a single room.

**Split Room** divides one room in two: click across the room to place the cut line, then press **Enter**.

## Views

- **Page Up** and **Page Down** step between floors and slice away everything above the active deck.
- **Solid Hull** above the viewport toggles solid exterior rendering in place of transparent glass.
- **Stand Here** in a floor right-click menu drops the camera to eye level.

## Rooms made elsewhere

When you first edit a room that was not built in Drydock, Drydock asks whether to track it. Choose **Track Rooms** to proceed, or the edit is cancelled. Any rooms you leave untouched stay unmodified.

## Saved rooms

Open **Interior › Save Room** to store selected rooms and their contents in the active project's prop library (requires an open project folder). Save the library in the Prop Library tab afterward. Saved rooms appear under **Furnish › Prop** in any ship in the project.
