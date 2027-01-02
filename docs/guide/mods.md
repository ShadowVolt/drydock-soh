# Mods and Play with Mods

Drydock includes a built-in **Mod Manager**, bundles the dual-platform OpenShores mod loader (`drydockmods.dll` on Windows x64, `libdrydockmods.so` on Linux x64), and ships with 7 bundled kit mods (`drydock-client` enabled by default; the other 6 are opt-in and disabled by default until enabled in the Mod Manager).

## Mod Manager and Play with Mods

Open the **Mods** dialog from **Tools › Mods…**, or click **Manage Mods…** on the **Mod Manager** card on the Welcome screen. The dialog has three tabs: **Installed**, **Catalog**, and **Advanced**.

- **Bundled loader:** Drydock automatically installs and updates the native mod loader in its managed mods folder (`drydockmods.dll` on Windows, `libdrydockmods.so` on Linux).
- **Bundled kit mods:**
  - `drydock-client` (enabled by default): OpenShores quality-of-life improvements, designer and hull-volume fixes, and native Wayland mouse-look on Linux (`wayland-mouse-look` / **Wayland Mouse Look**, on by default).
  - 6 opt-in kit mods (`default_enabled: false`, disabled by default until toggled on in the Mod Manager): `displays` (unified 2D and 3D ship displays and holograms), `announcer` (computer voice callouts and alert klaxons; uses `voice-default` for default computer voice callouts), `immersion` (combat light flickers, alert tinting, explosions, and plasma fires), `part-fx` (animated tagged parts, fold-out displays, rigged `.osmm` v2 models, and dynamic lights), `voice-default` (default ship computer voice pack), and `immersive-npcs` 1.1.3 (ambient NPCs on ships, stations, breathable ringworld cities with dome enclosures, and building interiors, with city flying, speech bubbles, dialogue cards, ambient room soundscapes, **Night Crowd** and **Ship Crew** options, ship crew count override via **Systems › Ship › NPC Crew**, and a zero-crew HUD card).
- **OpenShores path:** Drydock detects the default OpenShores executable automatically (including `bin/OpenShores` on Linux). Click **Browse…** in the **Mods** dialog to point to a different install.
- **Linux display:** Drydock uses Wayland natively when available. On Linux only, **Tools › Mods… › Advanced › Linux Display › Use XWayland (X11)** launches OpenShores under XWayland (`QT_QPA_PLATFORM=xcb`).
- **Launching:** Click **Play with Mods** to launch OpenShores with your active mods and loader. **Play Without Mods** appears only when the detected OpenShores build is unsupported or the mod loader is not installed, letting you start a clean vanilla session.
- **Options and display owners:** On the **Installed** tab, toggle individual mods and click **Configure…** on a mod card to edit its player options (use **← Back to Installed** to return and **Reset to Defaults** to revert). **Display Ownership Conflicts** appears at the bottom of **Installed** only when two or more enabled mods declare the same display kind.

## Portable WebAssembly mods

Non-mixin code mods run a single-file `.wasm` binary by default in both OpenShores and Drydock Preview. Set `"wasm"` in `mod.json` (preferred when both `"wasm"` and `"preview"` are present) or `"preview"`; both hosts load `wasm ?? preview`.

- **WASM-only manifests:** Non-mixin mods may set `"native": null`, `"native_linux": null`, `"preview": null`, and `"wasm": "<id>.wasm"`. Both OpenShores and Preview accept and run them.
- **Sandbox limits:** In OpenShores, `.wasm` mods run inside a sandboxed JIT runtime with a 256 MiB linear memory cap, per-call watchdog timeouts (2 s on start, 1 s of guest CPU time on per-frame and event callbacks — excluding host game-call wait time up to 60 s — and 500 ms on stop), and all 103 OSM API 1.3 calls. Any validation error, memory fault, trap, timeout, or failed start disables the mod cleanly and never falls back to a native binary.
- **Mixin mods:** Mods with `"uses": ["mixins"]` remain native-only (`.dll`/`.so`) and require `native` or `native_linux`.
- **Diagnostic switch:** Set `DRYDOCK_PREFER_NATIVE=1` in the OpenShores environment to run native binaries instead of `.wasm` for dual-shipped non-mixin mods.

## Animated model rigs (.osmm v2 and .osma)

Model packs can include skeletal `.osmm` v2 rigs and `.osma` animation clips converted from Blender `.glb` files (via `osm-sdk.mjs model-pack` or `convert-glb` in `drydock-mods`).

- **Limits:** Up to 64 joints and 50,000 triangles per skeletal rig, 64 clips per rig, 4 MiB per file, and 200,000 triangles per `models` pack.
- **Playback:** With `part-fx` enabled, GPU-skinned rigs animate in both Drydock's 3D viewport overlays and Preview using trigger-driven clips (`always`, `pwr`, `ftl`, `alert`, `gear`, `seat`, `dmg`) with 0.25 s crossfades and one-shot out-and-back playback.

## Placing mod objects, displays, and lights

Mods that declare `objects[]`, `behaviors[]`, or `displays[]` plug straight into Drydock's editing workflow.

- **Interior › Furnish › Mods** (8th shelf button) places mod displays, rigged models, and custom objects inside rooms.
- **Shift+A › Mod Object…** in the floating Add menu on the **Model** tab (not the top menu bar's **Add** menu) places mod objects anywhere on your ship.
- **Surface › Detailing** holds both face conversion tools: **Make Mod Light** sits on the left tool shelf beside **Lens**, and **Make Mod Display** sits inside the right-hand **Marks and panel lines** group.
- **Mod Behaviors** in the Inspector attaches and stacks behaviors on any selected part, with live 3D viewport gizmos and animated overlays.
- **Systems › Volumes and modules › System Markers** lets you pin custom locations for the 9 canonical ship systems (`#osm1-x-sys-*` markers) so damage, status, and immersion mods align with your layout.
- **Systems › Ship › NPC Crew** sets a default ship-wide NPC crew count (`0–120` or **Auto**) by writing or clearing a runtime-hidden `#osm1-x-immersive-npcs-crew-n{count}` marker. See [Stations and crew](stations-and-crew.md#npc-crew).

Display tags use `#osd1-<kind>`, `#osd2-<kind>`, or `#osm1-<tag-id>-<kind>` (for example, `#osm1-dd-status`). Each part's game group name holds up to **127 UTF-8 bytes**. Drydock displays a live byte counter as you edit tags and preserves mod tags when you rename rooms or move parts between them.

## Bundling packs in a ship

On the **Launch** tab, open **Ship Mods & Bundled Packs** (which lists packs referenced on the ship or already bundled) to embed up to 25.0 MB (25 MiB) of signed asset packs (`voice`, `klaxon`, `models`, `displays`, or `npc`) inside the `.SoH` file's `DRMODPK` chunk. Anyone who loads the ship receives those packs automatically with the design.

## Testing unsigned mods and Dev Mod Folders

1. Open **Tools › Mods… › Advanced › Dev Mod Folders**.
2. Add your working mod or asset-pack folder.
3. Click **Validate & Reload All** to check the manifest and hot-reload Editor tools, 3D viewport overlays, and Preview.

Unsigned mods and Dev Mod Folders are strictly local-only. They run in Drydock Preview and on allowlisted private IPv4 (RFC1918) servers (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`). OpenShores blocks outbound connections to public servers while any unsigned mod or dev folder is active.

## Authoring your own mods

Open **Help › Mod Authoring Guide** for the offline OSM API 1.3 handbook built into Drydock. For the osm.h C/C++ header, JSON schemas, the zero-dependency osm-sdk CLI, 9 starter templates, and source code for the kit mods and loader, visit [Drydock Mods on GitHub](https://github.com/ShadowVolt/drydock-mods).

For related features, see [Marks and displays](marks-and-displays.md), [Volumes and modules](volumes-and-modules.md), [Preview](preview.md), and [Finalize](finalize.md).
