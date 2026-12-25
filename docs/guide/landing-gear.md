# Landing gear

Model the legs as they stand on the ground, then let Drydock fold them.

1. Model each thing that moves as a part of its own: leg, foot, cover. Let the legs end at the same height, below everything else.
2. Select these parts and choose **Moving Parts › Landing gear › Make Landing Gear**.
3. Under **Modeled pose**, set each part to **Landed** or **Flying**. A cover that you modeled shut is **Flying**.
4. Click **Make Gear**.

Each part is now a piece, with a row on the timeline.

![Landing gear leg, foot, and cover shown landed, half folded, and flying above the timeline](../pictures/guide/landing-gear.webp)

## Moves

Click a piece, then:

- **Leg that folds:** click **Add Hinge**, then **Select in View**, and click the edge it turns on, or the round end of its pin. For a round leg without a pin, type **Hinge position** and **Axis** instead. Type the **Angle**. **Reverse Direction** turns it the other way.
- **Strut that goes straight up:** click **Add Slide** and type the distance.
- **Foot:** set **Attached to** to its leg. It goes along, and can have moves of its own.
- **Cover:** give it a hinge and tick **Return move**. It opens for the leg and shuts again. With **Keep covers open** it stays open while the ship is landed.

On the timeline, left is landed and right is flying. Drag a bar to change when a piece moves, or its ends to change how long. **Play** shows the whole move.

## Other side

**Mirror Gear** makes the same gear on the other side. Use it again after a change.

## Shape changes

1. Select the gear and choose **Moving Parts › Landing gear › Remove Pieces**. The pieces are ordinary Mesh parts again.
2. Change them.
3. Select one and choose **Restore Pieces**, in the same menu. The moves are still there.

The hinges stay where they were, so move them too if you moved a leg.

To add a part later, select it together with the gear and choose **Add Pieces**.

## Behavior in the game

- The ship stands on the lowest point of its hull and gear.
- Height and blocking change at once, while the picture still moves for about half a second.
- Gear blocks people up to 2 ft beyond its shape. If a way out leads between the legs, make each leg a gear of its own.
- Gear doesn't count as hull volume.
- Fewer **Stored steps** make the blueprint smaller and the move faster.
