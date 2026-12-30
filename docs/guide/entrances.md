# Entrances and hangars

An entrance pairs a hull door with an exterior ramp, stairs, or ladder down to the ground. It requires an interior room close behind the hull surface.

1. On the **Interior** tab, switch the viewport toggle to **Layout**.
2. Click **Entrance** and choose **Ramp**, **Stairs**, **Ladder**, or **Hatch**. (For **Hatch**, set **Surface** to **Auto**, **Wall**, or **Floor / Ceiling** to place belly or roof hatches.)
3. Click the hull where boarding should occur.

Drydock builds the doorway, exterior opening, and ground access automatically. Access ramps and ladders appear only when the door opens; preview them by selecting the door and running **Moving Parts › Play Door**.

If no room sits close enough behind that hull spot, Drydock drops a placement marker only. Pull a room wall closer, select the entrance in the right-hand list, and click **Build**.

Use **Open to Space** for an unsealed hull opening with no door or access structure. On a floor opening, enable **Rim Barrier** to prevent characters from walking straight off the edge.

## Height above ground

Drydock rebuilds the ramp, stairs, or ladder automatically whenever landing gear changes. The entrance card confirms whether the structure reaches the ground. If it falls short:

- **Something in the way:** relocate either the entrance or the blocking part.
- **Manual edits:** Drydock avoids overwriting manually modified access parts. Click **Reset** under **Manual Edits** to let it auto-fit again.

## Hangar

1. Build a room sized for the craft that will dock inside.
2. Click **Entrance**, choose **Placeholder**, enter **Width** and **Height**, and click the hull against that room.
3. On the entrance card, set **Ground access** to **None**.
4. Check **Hangar door**, and check **Vehicle access** if ground vehicles should trigger it too.
5. Click **Build**.

Pilots trigger hangar doors remotely from inside or from up to 457 m away. For a doorless space hangar, select **Open to Space** under **Entrance**.

In space, docked craft stay pinned inside a hangar only when gravity is active. Fit the **Life Support Gravity Module** under **Systems › Modules**.

## Ship fit

Select the hangar and run **Interior › Test Ship Fit**. Load a ship file, type custom dimensions, or select a vehicle to inspect clearance both at rest and along the entry path.

## Vehicles

Find vehicle pads under **Furnish › Vehicles**:

| Part | Use |
|---|---|
| **Hangar** | Dedicated hangar spot for docked craft |
| **Launcher** | Launches vehicles outward; requires a matching hull door aligned in front of it |
| **Runway** | Recovers incoming vehicles to an open parking spot without needing a door |
| **Parking** | Dedicated parking spot for a single vehicle type |
