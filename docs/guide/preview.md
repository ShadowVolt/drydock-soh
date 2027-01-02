# Preview

Press **F5** to run your ship under the game's simulation rules: walk aboard, fly it, and issue crew orders. Press **F5** again to stop. Nothing you do while walking or flying modifies your design file.

## Start

Click the arrow beside **Preview** to configure startup options (saved for future sessions):

- **Ship location:** on the ground, in space, in the air, or underwater.
- **Start position:** aboard, outside, or at the current camera.
- **Ship quality:** matches the part quality setting on the **Systems** tab.
- **Enemy ship:** load a target ship for a test fight.
- **Clouds** and **Planets:** toggle atmosphere clouds and nearby planets.

Ships start unpowered and dark. Press **P** to switch power on.

Press **Enter** or right-click to unlock the cursor and open the quick bar (**Location**, **Ship**, **Crew**, **Fight**, **Tune**, and **Leave**), or hold **Ctrl** to free the cursor temporarily. Press **Enter** again to recapture the cursor, or press **Esc** to step back and leave Preview.

## On foot

Press **E** to open doors, grab ladders, sit at stations, or talk to NPCs when the crosshair shows `[E] Talk` (press **1**–**4** to pick a dialogue choice, or **Esc** to close the card). Inside a lift, press a number key to pick a stop. Press **Shift+Enter** to exit Preview immediately with whatever part you are looking at selected.

Controls default to the **Classic** key set (press **N** to toggle **Modern**). To test with your character file, select it under **Preferences › View** and press **B** in Preview: your first-person character body is visible in view, wing/flight-capable characters can fly, hover, and glide using jump/crouch and movement keys, and a live stamina bar displays on the HUD.

## Manual flight

Sit at the helm. Controls default to the Classic set; press **N** before sitting down to switch to the Modern set.

| Key | Action |
|---|---|
| **G** | Toggle gravity drive |
| **Page Up**, **Page Down** | Throttle |
| **W S**, **A D**, **Z C** | Pitch, yaw, roll |
| **Arrow keys** | Thrust up, down, left, right |
| **Space** | Brake |
| **Delete** | All stop |
| **Shift+G** | Landing gear |

**Takeoff:** enable the gravity drive, hold **Up**, then increase throttle.

**Landing:** approach slowly and level, lower the landing gear, stop with **Delete** and **Space**, and hold **Down** until settled on the ground.

## Autonomous crew flight

Ensure the ship has power plus crew assigned to both the helm and navigator stations, then leave both seats vacant.

1. Press **F9** (or **F2**) to open the **Spacecraft** window.
2. Select an order with **Up** and **Down** (travel, orbit, land, or wait).
3. Move to **New** with **Left** and **Right**, then press **Enter**. Use **Add** to queue follow-up orders.

The window also reports anything blocking an order.

To execute multiple queued orders automatically, press **Shift+F3**, select an officer, and pick **Take The Con**. Without an officer in charge, orders will not advance automatically.

Press **F4** to inspect every person aboard, their current task, and any blockers. Select an entry and press **Enter** to exit Preview at that spot. See [Crew problems](crew-problems.md).

## Top View

Press **Backspace** on foot or seated to toggle overhead Top View (at Sensors, **Backspace** unlocks targets instead). Use **[** and **]** to change camera distance (closer or farther), and **Ctrl+[** and **Ctrl+]** to change camera angle.

## Changes in flight

Press **F8** to adjust system volume sliders live; each change updates the design immediately as one undo step. Changing a module restarts the simulation.

Press **Shift+F5** to restart Preview after making any other edits to the design.

## Mods in Preview

Enabled WebAssembly code mods and signed asset packs run live inside Preview. Non-mixin mods load `"wasm"` (preferred) or `"preview"` from `mod.json`, including WASM-only manifests (`"native": null`, `"native_linux": null`, `"wasm": "<id>.wasm"`). The bundled Preview kit mods (`displays`, `announcer`, `immersion`, `part-fx`, `voice-default`, and `immersive-npcs`) start disabled by default (`default_enabled: false`) and run live in Preview once toggled on in **Tools › Mods…**:

- 2D telemetry displays and 3D holograms update from live Preview telemetry.
- Animated tagged parts, fold-out displays, skeletal `.osmm` v2 rigged models with `.osma` clips (up to 64 joints and 50,000 triangles per rig, 0.25 s crossfades), dynamic lights, and particles react to power, alert level, FTL, landing gear, and damage.
- 3D audio plays computer voice callouts, alert klaxons, combat effects, and ambient room soundscapes.
- When `immersive-npcs` 1.1.3 is enabled, GPU-instanced NPC actors walk ships with 3D speech bubbles, crosshair `[E] Talk` dialogue cards, and support for the **Systems › Ship › NPC Crew** count override (`0–120` or **Auto**, where `0` disables ambient ship crew).
- Folders registered under **Tools › Mods… › Advanced › Dev Mod Folders** (or via **Mod Manager** → **Manage Mods…** on the Welcome screen) reload live when you click **Validate & Reload All**.

See [Mods and Play with Mods](mods.md) for details.

## Differences from the game

- **G**, **P**, and **I** cycle ship location and toggle power and landing gear while on foot; in OpenShores, crew and pilots handle those controls.
- Overspeed flight and hard falls deal no damage, though Preview warns when they would.
- Ships left in mid-air hold position until the drive engages instead of falling.
- Crew who fall overboard in atmosphere are placed back aboard.
- Only two star systems exist, and their worlds stay stationary.
- Designer stations and game tables are inactive, and some buttons at other stations have no effect.
