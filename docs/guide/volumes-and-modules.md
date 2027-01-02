# Volumes and modules

Every ship system claims a share of total hull volume. On the **Systems** tab under **Volumes and modules**, click **Set starter volumes**, then adjust the sliders as needed.

Increasing any system deducts volume from **Framework** first. Click **Full report** to compare the game's calculated figures alongside the sliders.

## Systems

| System | Gives | Depends on |
|---|---|---|
| **Framework** | Hit points (4x as many per cubic meter as other systems) | Whatever volume remains |
| **Armor** | Extra hit points across the entire hull | Increases hull mass |
| **Maneuver drive** | Acceleration and turn rate | Power, total mass |
| **Power plant** | Electricity for all ship systems | Fuel (except solar arrays) |
| **Capacitor** | Stored energy for FTL jumps and energy weapon bays | Power plant |
| **Fuel** | Endurance while underway | Nothing |
| **Life support** | Air for everyone aboard (about 1 cubic meter per berth) | Power |
| **Cryo** | Long-term sleep capacity for cryo berths | Cryo berths |
| **Sensors** | Detection range (required by bays and transporters) | Sensor station |
| **Shields** | Energy barrier protection | Shield station, power |
| **FTL drive** | Interstellar travel | Engineer station, capacitor, hull volume |
| **Bay** | Weapon or utility bay system | Fire Control station |
| **Hold** | Cargo capacity | A room set to **Hold** |

Allocating 5% of hull volume to Armor doubles both empty hull mass and hit points. If maneuverability feels sluggish, check [Slow ship](slow-ship.md).

## Modules

All module choices live in one section beneath the volume sliders. Hover over any module to preview stat changes, then click to fit it.

To enable artificial gravity aboard ship, fit the **Life Support Gravity Module**.

## Changed hull

- **Larger hull:** extra volume stays unassigned until you click **Apply**, which adds it to **Framework**.
- **Smaller hull:** click **Fit to hull volume** to trim excess volume from **Framework** first, then from other systems.

## More hull volume

The game samples Hull parts only, typically on a 1-meter grid. Mesh parts, landing gear, and turrets contribute zero volume, and interior rooms subtract zero volume.

- Widen or thicken hull shapes. Sections thinner than 1 meter can miss sample points and count for nothing.
- Build closed solid volumes. A sealed body counts its full interior, whereas a shell of thin plates counts little more than the plates themselves (putting a separate box inside a thin shell does nothing in the game).
- Seal gaps so adjacent parts actually touch.
- [Finalize](finalize.md) shifts its exported copy by less than 1 meter when doing so captures extra volume, without altering your geometry.

More hull volume also increases ship mass.

## Quality

- **Chosen quality** (on **Systems › Volumes and modules**): drives the displayed figures and **Preview**. Set it to match the material quality you plan to build with.
- **Minimum quality** (in **Systems › Ship**, above **NPC Crew**): the baseline the game validates and enforces when the blueprint is built.

## Streamlining

Set streamlining under **Ship** on the **Systems** tab. Each tier adds both mass and hull strength. Pick at least **Atmospheric** for ships meant to fly inside atmospheres.

## Mod system markers

On **Systems › Volumes and modules**, scroll below **Modules** to **System Markers** to pin custom positions for the 9 canonical ship systems (`#osm1-x-sys-*` markers) so damage, status, and immersion mods place alerts and effects accurately on your ship. Use **Pin Location**, **Move Pin**, or **Cancel Pin** to set a marker (it reads **Auto** when unpinned), or **Clear** to reset it. See [Mods and Play with Mods](mods.md).
