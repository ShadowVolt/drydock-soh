# Landing gear

Model each leg in its landed stance, then configure Drydock to fold it away during flight.

1. Build every moving piece as a separate part: leg, foot, and bay cover. Align the bottoms of all legs at the same height, lower than the rest of the ship.
2. Select those parts and choose **Moving Parts › Make Landing Gear**.
3. Under **Modeled pose**, mark each part as **Landed** or **Flying**. For example, a bay cover modeled shut starts in the **Flying** pose.
4. Click **Make Gear**.

Each part becomes an animated piece with a dedicated row on the timeline.

![Landing gear leg, foot, and cover shown landed, half folded, and flying above the timeline](../pictures/guide/landing-gear.webp)

## Moves

Select a piece and add motion steps:

- **Folding leg:** click **Add Hinge**, choose **Select in View**, and pick the pivot edge or the circular end of a hinge pin. For smooth round legs without pins, enter **Hinge position** and **Axis** manually. Set the **Angle**, and click **Reverse Direction** to invert the swing.
- **Telescoping strut:** click **Add Slide** and enter the **Slide distance** (X, Y, Z).
- **Foot:** set **Attached to** to its parent leg so it rides along, optionally adding extra fold moves.
- **Bay cover:** add a hinge and check **Return move** so it opens to clear the leg and closes afterward. Check **Keep covers open** if it should remain open while landed.

Along the timeline, left represents landed and right represents flying. Drag a bar to shift when a piece starts moving, or drag its ends to change duration. Click **Play** to preview the full cycle.

## Other side

Click **Mirror Gear** to generate a symmetrical copy on the opposite side of the ship. Re-run **Mirror Gear** whenever you modify the original.

## Shape changes

1. Select the gear and choose **Moving Parts › Remove Pieces**. This converts the pieces back to ordinary Mesh parts.
2. Edit their geometry as needed.
3. Select one piece and choose **Moving Parts › Restore Pieces**. Existing animation moves remain intact.

Because hinge positions do not shift automatically when geometry moves, adjust hinges manually if you relocate a leg.

To attach extra parts later, select them alongside the gear and choose **Moving Parts › Add Pieces** (or click **Add Selected Part** / **Add N Selected Parts** in the open Gear Motion panel).

## Behavior in the game

- The ship rests on the lowest point of its hull and landing gear combined.
- Ground height and collision switch immediately when gear toggles, while the visual animation plays over roughly half a second.
- Gear collision extends up to 2 ft beyond its visible shape. If a boarding route passes between two legs, make each leg an independent landing gear.
- Landing gear contributes zero hull volume.
- Reducing **Stored steps** shrinks the blueprint size and speeds up the fold animation.
