# Entrances and hangars

An entrance is a door in the hull with a way down to the ground. It needs a room close behind the hull.

1. On the **Interior** tab, choose **Layout** over the view.
2. Click **Entrance** and choose **Ramp**, **Stairs** or **Ladder**.
3. Click the hull where people should come in.

That makes the door, the opening and the way down. The way down shows only while the door is open: select the door, then **Moving Parts › Door › Play Door**.

If no room is close enough, only the place is marked. Pull a room's wall closer, click the entrance in the list at the right and press **Build**.

**Open to Space** makes an opening without a door or a way down. In a floor, people can step off its rim unless you turn on **Rim Barrier**.

## Height above ground

When you change the landing gear, Drydock lays the ramp, stairs or ladder again. The card of the entrance says whether it reaches the ground. If it doesn't:

- **Something in the way:** move the entrance, or the part that blocks it.
- **Changed by hand:** Drydock leaves such a part alone. **Reset**, under **Manual Edits**, lets it follow again.

## Hangar

1. Make a room for the ship that will park there.
2. Click **Entrance**, choose **Placeholder**, type **Width** and **Height** and click the hull at that room.
3. On the card, set **Ground access** to **None**.
4. Tick **Hangar door**, and **Vehicle access** if vehicles should open it too.
5. Press **Build**.

Pilots open the door by remote, from inside or from up to 457 m away. A hangar can also be open to space, without a door: choose **Open to Space** under **Entrance**.

In space, a ship stays in the hangar only if there is gravity. Choose the **Life Support Gravity Module** under **Modules**, on the **Systems** tab.

## Ship fit

Select the hangar and choose **Interior › Test Ship Fit**. Load a ship file, type a size or choose a vehicle. The view shows where it touches, at rest and on the way in.

## Vehicles

In **Furnish**, under **Vehicles**:

| Part | Use |
|---|---|
| **Parking** | A spot for one kind of vehicle |
| **Launcher** | Sends vehicles out. Needs a door of its own in the hull, in line with it |
| **Runway** | Brings vehicles in to a free parking spot. Needs no door |
