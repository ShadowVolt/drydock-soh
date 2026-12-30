# Volumes and modules

Every system takes a share of the hull volume. On the **Systems** tab, under **Volumes and modules**, click **Set starter volumes** and move the sliders from there.

What you give to one system comes out of **Framework** first. **Full report** opens the game's own figures beside the sliders.

## Systems

| System | Gives | Depends on |
|---|---|---|
| **Framework** | Hits, four times as many per m³ as the rest | What the others leave |
| **Armor** | More hits for the whole hull | Makes the hull heavier |
| **Maneuver drive** | Acceleration and turning | Power, total mass |
| **Power plant** | Power for everything | Fuel, except with a solar array |
| **Capacitor** | Stored power, to start an FTL drive and fire energy bays | Power plant |
| **Fuel** | Time under way | Nothing |
| **Life support** | Air for the people aboard, about 1 m³ a berth | Power |
| **Sensors** | Range, also for bays and transporter | A sensor station |
| **Shields** | Protection | A shield station, power |
| **FTL drive** | Travel between stars | An engineer station, capacitor, hull volume |
| **Bay** | A weapon or another device | A fire control station |
| **Hold** | Cargo | A room set to **Hold** |

Armor of 5% of the hull volume doubles both the weight of the empty hull and its hits. For the drive, see [Slow ship](slow-ship.md).

## Modules

All modules are in one section under the sliders. Point at one to see what would change, and click to fit it.

For gravity aboard, choose the **Life Support Gravity Module**.

## Changed hull

- **Larger hull:** the new volume belongs to no system yet. **Apply** gives it to **Framework**.
- **Smaller hull:** **Fit to hull volume** takes what is missing from **Framework** first, then from the others.

## More hull volume

The game counts Hull parts only, usually on a grid with a point every meter. Mesh parts, landing gear and turrets add nothing, and rooms take nothing away.

- Make the hull wider or higher. A part thinner than a meter can miss the points and count for nothing.
- Build the hull as closed bodies. A closed body counts what is inside it, while a shell of thin plates counts little more than the plates. A box put inside such a shell does nothing in the game.
- Close the gaps: parts that should touch must touch.
- [Finalize](finalize.md) moves its copy by less than a meter if that gains volume. It adds nothing to the ship.

More hull also weighs more.

## Quality

- **Chosen quality:** the figures and Preview go by it. Set it to the quality you build with.
- **Minimum quality:** the game checks the design at it, and the ship can only be built from parts at least that good.

## Streamlining

Under **Ship**, on the same tab. Each step makes the hull heavier and stronger. Choose Atmospheric at least for a ship that flies in air.

## Mod system markers

On the **Systems** tab, you can also pin custom positions for the 9 canonical ship systems (`#osm1-x-sys-*` markers) so damage, status, and immersion mods report and place effects at the right spots in your ship. See [Mods and Play with Mods](mods.md).
