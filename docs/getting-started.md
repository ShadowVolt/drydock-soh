# Getting started

From an empty file to a small ship of your own, walked through and flown in Preview.

Right-drag turns the view, **Shift** with it slides, the wheel zooms, and **Home** shows the whole ship. **Ctrl+Z** undoes anything, **Ctrl+S** saves. If you know Blender, most of its keys work here.

## 1. Body

Click **New Design**, press **Shift+A** and choose **Box**. Type **Width**, **Length** and **Height** at the right, with **Enter** after each. Make it the thickest stretch of the body, at least 3 m high so that a room fits. Bow and stern grow out of it, and a small ship ends up 25 to 40 m long.

1. Press **Tab** to edit the box and **3** to select faces. Click the face at the bow, where the green line on the ground points.
2. Press **E**, move the pointer and click. That adds a segment.
3. Press **S**, make the end smaller and click. **S**, **X** changes only the width, **S**, **Z** only the height. **G**, **Z** raises or lowers it.
4. The face stays selected, so repeat **E** and **S** until the bow is done. Then do the stern.

Two or three segments at each end are plenty. Pull, look and undo until you like the outline.

To widen the middle, press **Ctrl+R**, click a long edge and press **Enter**. That cuts a ring around the hull. Press **2**, click the ring on one side and pull it out with **G**, **X**. The other side follows, because **Symmetry** is on.

![Box hull in three steps: plain box, one extruded segment, and scaled bow](pictures/first-ship/start-body.webp)

## 2. Check the shape

Leave edit mode with **Tab** and turn on **Form**, among the icons over the view. It draws the ship in one gray, so you see only the shape.

- **Side (3):** Does the outline run cleanly from bow to stern? Can you tell which end is the bow?
- **Above (7):** Does the width change where you want it to, and does the bow still belong to the rest? You'll often see the ship from here when you fly.
- **Angle:** Turn it slowly. Flat walls and sudden bends show up that the other two views hide.

Fix what bothers you most, look again, and leave the small things. A second click on **Form** turns it off.

Then the edges. In edit mode, select the faces that should run into each other (**Shift** adds more) and click **Smooth**, under **Shape** at the right. For a round nose, select the end and the faces around it, click **Smooth** and drag **Roundness**. Keep an edge hard where you want a clear line. More in [Curves and edges](guide/curves-and-edges.md).

## 3. Other shapes

Outside edit mode, add another box. It lands at the 3D cursor, inside the body, so move it out with **G**. For one on each side, tick **Both Sides** under **Item**. Then shape it the same way. One or two more shapes are enough. Let it reach into the body, so that no gap shows.

Go through the three views again before you go inside.

## 4. Rooms

On the **Interior** tab the hull turns to glass.

1. Press **7** and drag from corner to corner to draw the cockpit, near the bow but where the hull is still about 3 m high.
2. Press **3** for the side. **G**, **Z** moves the room up or down. If it sticks out, move it back or go to **Model** and make the hull higher there.
3. Type its **Name** at the right.
4. Press **7** and draw a second room behind it, a few meters away. While the cockpit is selected, the new floor comes out level with it.
5. Tilt the view until you see the wall between them. Pull the middle of that wall toward the other room until the line in the lower left corner says that it joins. That is your hallway. From straight above you'd move the whole wall instead.

**Stand Here** at the right shows the selected room at eye height. **W A S D** walks, **Esc** takes you back.

![Two rooms inside a glass hull with a hallway pulled halfway between them](pictures/first-ship/start-rooms.webp)

## 5. Window and helm

Click the cockpit in the list at the right. Press **Ctrl+1** to look from the stern, and tilt the view until the front wall shows.

1. Click **Opening**, choose **Window** and click high on the front wall. It goes right through the hull. **Esc** puts the tool away.
2. Over the view, switch from **Layout** to **Furnish**. Click **Station**, choose **Helm** and click the wall below the window. It comes with a screen, and with a desk and a seat as plain blocks, to be [replaced](guide/furniture.md) when you like.

![Cockpit from behind and above with a front window and helm below it](pictures/first-ship/start-window-and-helm.webp)

## 6. Color

On the **Surface** tab, click the hull and choose a **Color**, under **Finish** at the right. For single faces, turn on **Faces** over the view.

Two colors are enough. Put the second where the shape gives you a reason, and check from far away that you can tell them apart.

Leave [textures](texturing.md) until you're sure of the shape. Flat color survives changes to the hull, painted textures mostly don't.

## 7. Systems

On the **Systems** tab, under **Volumes and modules**, click **Set starter volumes**. If the status bar says that the ship stays slow, raise **Maneuver drive** in the same list. A quarter of the hull volume is plenty. Only if it says that the hull has too little volume, press **Ctrl+Z**, make the body larger and click again.

## 8. Preview

Press **F5**. You are aboard, in space, with the power off.

1. **P** turns the power on. It's still on the next time you press **F5**.
2. Walk from room to room with **W A S D**. If you catch on something or the cockpit is too tight, **Shift+Enter** takes you out on the spot to fix it.
3. Walk up to the helm until **E: sit down** appears, and press **E**.
4. **G** turns on the gravity drive, **Page Up** raises the throttle.
5. **A** and **D** turn, **W** and **S** pitch.
6. **Backspace** switches to the view from above and back.

**Delete** is all stop. **F5** ends Preview.

![Finished starter ship flying above a planet in Preview](pictures/first-ship/start-in-flight.webp)

## Next steps

- [Ready for the game](guide/ready-for-the-game.md): what the ship still needs, such as a way in, landing gear and a crew with berths.
- [Preview](guide/preview.md): landing, letting the crew fly, and running live mods.
- [Mods and Play with Mods](guide/mods.md): bundled mod loader and signed kit mods, placing mod objects and displays, and launching OpenShores with mods.
- [Outliner and parts](guide/outliner-and-parts.md): Collections, Rooms, interchangeable part types, and explicit station pairing.
- [Building Guide](building-guide.md): a larger ship, from plan to launch.
