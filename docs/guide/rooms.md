# Rooms

On the **Interior** tab, with the switch over the view on **Layout**, drag from corner to corner to draw a room. Then point at one of its walls, floors or edges and drag it. The line in the lower left corner says what comes of it.

What you draw starts inside what you point at: on a floor that shows, else in the room or hull part under the pointer, halfway up. It lights up with its name. **T** goes on to the part behind it. You can type the height while you drag.

New rooms, hallways and doors are sized for the **Player size** at the right, which shows while nothing is selected.

## Room shape

| Drag | Result |
|---|---|
| Wall, outward | A bay, or a hallway if you pull farther than it is wide. It opens into a room it meets |
| Wall, inward | A raised floor, or a ledge to walk under if you took the wall above head height. In a room that floats, on a round wall and in a room from a model: a [platform](#platforms) |
| Mouth of a hallway or bottom of an opening, inward | A platform as wide as the opening, in the same rooms |
| Wall that you clicked first | The whole wall moves |
| Ceiling | Height |
| Edge of the floor, up or down | A slope |
| Corner of a selected room | The corner moves |
| End of a hallway | Length. Upward first, it climbs |
| Middle of a hallway | A bend |
| Upright edge at a hallway's end | A room |

If you wanted something else, open **Shape** at the right and choose it beside **Change to**. For an exact amount, type it while you drag.

**Tab** opens the room in edit mode, like a hull.

![Plain room on the Interior tab with a bay on one wall and a hallway on another](../pictures/guide/rooms.webp)

## Other shapes

Click **Room** on the shelf.

- **Round**, **Dome** and **Ball:** click where the room goes. In a ball people walk all around the inside.
- **By Corners:** click the corners of the floor and press **Enter**.
- **From Model:** click a hull part, and its whole inside becomes a room. See [Rooms from hull parts](#rooms-from-hull-parts). For a room of parts you built or imported, **Shift**+click them and click **Create Room**.
- **Hull Interior:** the space that several parts of the hull enclose becomes the room. With **Use Hull Walls** it moves and changes only with the hull.

## Rooms from hull parts

Model a cupola or a pod, then use **From Model** on it. People can go up to the hull, and they float unless you choose a **Gravity**.

Nothing that shows is added, so from inside one looks through the hull into space. **Add Inner Walls** copies the hull's inner faces as walls. The card says how far from the hull people stop.

The room goes with its part: move or reshape the part on the **Model** tab. Pull its wall out for a hallway, or in for a platform. Doors and windows go into it as into any wall.

A part is refused if it isn't closed, is too narrow for a person or is too complex. Draw a room in it then.

Rooms made from hull parts before keep their shape. **Refit Walkable Space** gives them the whole inside.

## Editing room parts and walkable space

- **Step inside a room:** isolate a room to work directly on its walls, floors, and furniture without disturbing the rest of the ship.
- **Edit walkable space directly:** select a **Hull Interior** room's walkable-space mesh in edit mode (**Tab**) to move vertices and grips directly in 3D.
- **Manage room ownership:** use **Detach from Room**, **Regenerate Inner Walls**, or **Generate Inner Walls from Hull** on room-owned meshes. See [Outliner and parts](outliner-and-parts.md) for **Auto** and **Custom** badges, **Room** dropdown reassignment, and **Match groups**.
- **Safer room deletion:** deleting a room that owns inner walls or custom parts offers **Delete Room & Parts**, **Delete Room Only (Keep Meshes)**, or **Cancel**. You can also delete and rename selected rooms directly in **Model** mode.

## Platforms

A platform is a floor of its own in a room, with its own gravity. Around it people can float.

Pull one out of a wall, or click **Platform** on the shelf:

- **Box:** drag it.
- **By Corners:** click the corners and press **Enter**.
- **Whole Floor:** click at a height. The floor reaches the walls or the hull all round.

In the list it stands under its room. Move, rotate and pull it like a room. Upside down it is the ground of a dome that hangs overhead.

On its card:

- **Gravity Height:** **Jump Out** lets a jump leave the platform, **Full Height** goes up to the ceiling, or type a height. The game's default human can't jump out at any height.
- **Edges:** **Open** to begin with, so people step off. **Held** puts an unseen barrier there. Rooms have **Edges** too.

Stairs, ramps and ladders between platforms have gravity of their own, so nobody floats off on the way.

## Niches and recesses

Switch to **Furnish**, click **Shape**, and place a shape so that it reaches into the wall. Select it and click **Cut Out of** with the room's name. The room gets larger by the shape, and the shape is gone.

## Position and copies

Click a room in the list at the right to select it. A room from a hull part moves only with its part. For the others:

- **G** moves it and **R** rotates it, with everything in it. Hallways to other rooms stretch along.
- **Shift+D** copies it. **Alt+D** makes a linked copy, and a change to one then changes both.
- **Symmetry**, over the view, makes what you draw or pull from then on for the other side of the ship too.

## Join, merge and split

Select two rooms, the second with **Shift**, and open the **Interior** menu. **Join Rooms** connects them by a door, an opening or a hallway. **Merge Rooms** makes one room of them.

**Split Room** divides one: click a line across it and press **Enter**.

## Views

- **Page Up** and **Page Down** go from floor to floor and cut away what is above.
- **Solid Hull**, over the view, shows the hull in place of the glass.
- **Stand Here** in a floor's right-click menu shows the room at eye height.

## Rooms made elsewhere

When you first change a room that wasn't made in Drydock, it asks whether to keep track of it. Choose **Track Rooms**, or the change isn't made. Parts you don't change stay as they are.

## Saved rooms

**Save Room**, in the **Interior** menu, puts the selected rooms into the project's prop library with everything in them. That needs an open project folder. Save the library in its own tab afterward. In any ship of the project, the room is then under **Prop** on **Furnish**.
