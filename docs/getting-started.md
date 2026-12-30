# Getting started

Go from an empty file to a small ship you can walk through and fly in Preview.

Quick viewport controls: right-drag to orbit, **Shift** + right-drag to pan, scroll to zoom, and press **Home** to frame the whole ship. Press **Ctrl+Z** to undo and **Ctrl+S** to save. If you already use Blender, most of the same shortcuts work here.

## 1. Build the hull

Click **New Design**, press **Shift+A**, and choose **Box**. In the Add Box panel that opens, enter **X**, **Y**, and **Z** under **Size**, pressing **Enter** after each (afterwards, the same dimensions appear as **Width**, **Length**, and **Height** under **Item › Size**). Start with the thickest midsection of your hull, at least 3 m tall so a room fits inside. You will extend the bow and stern out from it — aim for 25 to 40 m overall for a small starter ship.

1. Press **Tab** to enter edit mode, then press **3** for face selection. Click the bow face (the end where the green ground line points).
2. Press **E**, move the pointer, and click to extrude a new segment.
3. Press **S**, shrink the end slightly, and click. Use **S** then **X** for width only, **S** then **Z** for height only, or **G** then **Z** to raise or lower the face.
4. That face stays selected, so keep repeating **E** and **S** until the bow looks right. Repeat on the opposite end for the stern.

Two or three segments at each end are plenty. Pull, orbit, and undo until you like the silhouette.

To widen the middle, press **Ctrl+R**, click a long edge, and press **Enter** to cut a loop around the hull. Press **2** for edge selection, click the loop on one side, and pull it outward with **G** then **X**. **Symmetry** is enabled by default, so the other side follows automatically.

![Box hull in three steps: plain box, one extruded segment, and scaled bow](pictures/first-ship/start-body.webp)

## 2. Check the shape

Press **Tab** to leave edit mode and click **Form** in the icon bar above the viewport. It shades the ship in flat gray so you can judge geometry without color distractions.

- **Side (3):** Does the silhouette flow cleanly from bow to stern? Is it obvious which end points forward?
- **Above (7):** Does the width taper where you expect, and does the bow align naturally with the body? You will spend much of your flight time at this angle.
- **Angle:** Orbit slowly to catch flat walls or sudden kinks that orthographic views hide.

Fix the biggest issues first, leave minor tweaks for later, and click **Form** again to exit.

Next, soften the curves you want blended. In edit mode, select adjacent faces (**Shift** adds to the selection) and click **Smooth** under **Shape** on the right. For a rounded nose, select the end face plus its neighbors, click **Smooth**, and drag **Roundness**. Leave edges hard wherever you want crisp creases. See [Curves and edges](guide/curves-and-edges.md) for details.

## 3. Add secondary shapes

Exit edit mode and add another box. It appears at the 3D cursor inside the hull, so pull it outward with **G**. To mirror it across the ship, check **Both Sides** under **Item**. Shape it the same way as the main body — one or two extra shapes are enough. Overlap them slightly into the hull so no gaps appear.

Check the side, top, and angled views again before building the interior.

## 4. Lay out rooms

Switch to the **Interior** tab. The hull turns translucent so you can see inside.

1. Press **7** (top view) and drag corner to corner to draw the cockpit near the bow, where the hull is still about 3 m tall.
2. Press **3** (side view) and use **G** then **Z** to adjust floor height. If the room pokes outside the hull, nudge it back in or switch to **Model** and make the hull taller.
3. Give the room a **Name** on the right.
4. Press **7** and draw a second room a few meters behind the cockpit. While the cockpit stays selected, the new floor automatically aligns with it.
5. Orbit until you can clearly see the wall facing the second room. Drag the center of that wall toward the second room until the status line at the bottom left says they join — that creates a hallway. (Dragging from straight overhead moves the whole wall instead.)

Click **Stand Here** on the right to preview the selected room at eye height. Walk with **W A S D** and press **Esc** to return.

![Two rooms inside a glass hull with a hallway pulled halfway between them](pictures/first-ship/start-rooms.webp)

## 5. Place a window and helm

Select the cockpit in the list on the right. Press **Ctrl+1** to look forward from the stern, then tilt the view slightly until the front wall shows clearly.

1. Click **Window** on the shelf, choose **Wall Window**, and click high on the front wall. It cuts straight through both the room wall and the hull. Press **Esc** to put the tool away.
2. In the bar above the viewport, switch from **Layout** to **Furnish**. Click **Station**, choose **Helm**, and click the wall beneath the window. Drydock places a screen along with placeholder desk and seat blocks that you can [replace](guide/furniture.md) whenever you want.

![Cockpit from behind and above with a front window and helm below it](pictures/first-ship/start-window-and-helm.webp)

## 6. Paint the hull

Switch to the **Surface** tab, click the hull, and pick a **Color** under **Finish › Paint** on the right (rather than **Glow**). To paint individual faces, toggle **Faces** above the viewport.

Two colors are plenty to start. Place the second color where the geometry changes, then zoom out to verify both colors stay clearly separated.

Wait to add [textures](texturing.md) until you are happy with the shape. Flat colors survive hull edits; painted textures usually need to be redone.

## 7. Fit starter systems

Switch to the **Systems** tab, open **Volumes and modules**, and click **Set starter volumes**.

If the status bar warns that the ship will be slow, increase **Maneuver drive** in the same list — about a quarter of the hull volume is plenty. If it reports too little hull volume, press **Ctrl+Z**, enlarge the hull, and click **Set starter volumes** again.

## 8. Fly in Preview

Press **F5** to step aboard your ship in space, with power off.

1. Press **P** to turn power on. Drydock remembers this setting the next time you press **F5**.
2. Walk between rooms with **W A S D**. If you snag on geometry or the cockpit feels cramped, press **Shift+Enter** to drop straight back into editing at that exact spot.
3. Walk up to the helm until **E: sit down** appears, then press **E**.
4. Press **G** to engage the gravity drive and **Page Up** to raise the throttle.
5. Turn with **A** and **D**, and pitch with **W** and **S**.
6. Press **Backspace** to toggle the overhead flight view.

Press **Delete** for all stop, and press **F5** to leave Preview.

![Finished starter ship flying above a planet in Preview](pictures/first-ship/start-in-flight.webp)

## Next steps

- [Ready for the game](guide/ready-for-the-game.md) — what your ship still needs before launch, including entryways, landing gear, crew, and berths.
- [Preview](guide/preview.md) — landing, handing control to your crew, and testing live mods.
- [Mods and Play with Mods](guide/mods.md) — bundled mod loader and signed kit mods, placing mod objects and displays, and launching OpenShores with mods.
- [Outliner and parts](guide/outliner-and-parts.md) — Collections, Rooms, interchangeable part types, and explicit station pairing.
- [Building Guide](building-guide.md) — a structured checklist for building a larger ship from plan to launch.
