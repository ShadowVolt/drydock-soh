# Preview

**F5** runs the ship by the game's rules: walk through it, fly it, give orders. **F5** again ends it. Walking and flying change nothing in the design.

## Start

The arrow beside **Preview** opens the options. Drydock keeps them for the next start.

- **Ship location:** on the ground, in space, in the air or under water.
- **Start position:** aboard, outside, or where the camera is.
- **Ship quality:** the quality of the parts, the same number as on the **Systems** tab.

The ship starts without power, so it is dark. **P** turns the power on.

**Enter** or a right-click frees the cursor. A bar appears with ship location, power, crew and other switches. **Enter** takes the cursor back.

## On foot

**E** opens a door, takes hold of a ladder or sits down at a station. In a lift, press the number of the stop. **Shift+Enter** ends Preview on the spot with the part you look at selected.

To walk at your own character's height, choose its file under **Preferences › View** and press **B** in Preview.

## Flight by hand

Sit down at the helm. The keys are the Classic set. For the Modern set, press **N** before you sit down.

| Key | Action |
|---|---|
| **G** | Gravity drive on or off |
| **Page Up**, **Page Down** | Throttle |
| **W S**, **A D**, **Z C** | Pitch, turn, roll |
| **Arrow keys** | Thrust up, down, left, right |
| **Space** | Brake |
| **Delete** | All stop |
| **Shift+G** | Landing gear |

**Takeoff:** turn on the drive, hold **Up**, then raise the throttle.

**Landing:** come in slowly and level, lower the gear, stop with **Delete** and **Space**, and hold **Down** until the ship stands.

## Flight by the crew

The ship needs power and crew at the helm and at a navigator station. Leave both seats to them.

1. Press **F2** for the **Spacecraft** window.
2. Choose an order with **Up** and **Down**: travel, orbit, land or wait.
3. Go to **New** with **Left** and **Right**, and press **Enter**. **Add** puts further orders after it.

The window also says what is holding up an order.

For several orders in a row, press **Shift+F3**, select an officer and choose **Take The Con**. Without an officer in charge, no order is ticked off by itself.

**F4** lists everybody aboard, what they are doing and what stopped them. Select one and press **Enter** to leave Preview at that place. See [Crew problems](crew-problems.md).

## Top View

**Backspace** switches between the seat and Top View, from above the ship. **[** and **]** change the height.

## Changes in flight

**F8** opens the volume sliders, and the ship follows at once. The changes go into the design, one undo step each. A new module restarts the ship.

**Shift+F5** restarts with any other change to the design.

## Mods in Preview

Enabled code mods (WebAssembly) and signed asset packs run live inside Preview, including the bundled kit mods (`displays`, `announcer`, `immersion`, `part-fx`, and `voice-default`):

- 2D telemetry displays and 3D holograms update from live Preview telemetry.
- Animated tagged parts, fold-out displays, rigged models, dynamic lights, and particles react to power, alert level, FTL, landing gear, and damage.
- 3D audio plays computer voice callouts, alert klaxons, and combat effects.
- Folders registered under **Mods Manager › Advanced › Dev Mod Folders** reload live when you click **Validate & Reload All**.

See [Mods and Play with Mods](mods.md) for details.

## Differences from the game

- **P** and **I** on foot switch the power and the landing gear. In the game, the crew and the pilot do that.
- Flying too fast and hard falls do no damage. Preview tells you when they would.
- A ship in the air stays where it is until its drive runs. In the game it would fall.
- If one of the crew falls out in the air, they are put back aboard.
- There are only two star systems. Their worlds stand still.
- Flying characters have to walk.
- Designer stations and game tables can't be used. Some buttons at the other stations do nothing.
