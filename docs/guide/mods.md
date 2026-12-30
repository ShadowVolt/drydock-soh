# Mods and Play with Mods

Drydock includes a built-in **Mod Manager**, bundles the dual-platform OpenShores mod loader (`drydockmods.dll` on Windows x64, `libdrydockmods.so` on Linux x64), and ships with 7 bundled kit mods (`drydock-client` enabled by default; the other 6 are opt-in and disabled by default until enabled in the Mod Manager).

## Mod Manager and Play with Mods

Open the **Mods** dialog from **Tools › Mods…**, or click **Manage Mods…** on the **Mod Manager** card on the Welcome screen. The dialog has three tabs: **Installed**, **Catalog**, and **Advanced**.

- **Bundled loader:** Drydock automatically installs and updates the native mod loader in its managed mods folder (`drydockmods.dll` on Windows, `libdrydockmods.so` on Linux).
- **Bundled kit mods:** `drydock-client` (enabled by default; OpenShores quality-of-life improvements plus designer and hull-volume fixes), and 6 opt-in kit mods (`default_enabled: false`, disabled by default until toggled on in the Mod Manager): `displays` (unified 2D and 3D ship displays and holograms), `announcer` (computer voice callouts and alert klaxons; uses `voice-default` for default computer voice callouts), `immersion` (combat light flickers, alert tinting, explosions, and plasma fires), `part-fx` (animated tagged parts, fold-out displays, rigged models, and dynamic lights), `voice-default` (default ship computer voice pack), and `immersive-npcs` (living ship and city NPCs, speech bubbles, dialogue cards, and ambient room soundscapes).
- **OpenShores path:** Drydock detects the default OpenShores executable automatically. Click **Browse…** in the **Mods** dialog to point to a different install.
- **Launching:** Click **Play with Mods** to launch OpenShores with your active mods and loader. **Play Without Mods** appears only when the detected OpenShores build is unsupported or the mod loader is not installed, letting you start a clean vanilla session.
- **Options and display owners:** On the **Installed** tab, toggle individual mods and click **Configure…** on a mod card to edit its player options (use **← Back to Installed** to return and **Reset to Defaults** to revert). **Display Ownership Conflicts** appears at the bottom of **Installed** only when two or more enabled mods declare the same display kind.

## Placing mod objects, displays, and lights

Mods that declare `objects[]`, `behaviors[]`, or `displays[]` plug straight into Drydock's editing workflow.

- **Interior › Furnish › Mods** (8th shelf button) places mod displays, rigged models, and custom objects inside rooms.
- **Shift+A › Mod Object…** in the floating Add menu on the **Model** tab (not the top menu bar's **Add** menu) places mod objects anywhere on your ship.
- **Surface › Detailing** holds both face conversion tools: **Make Mod Light** sits on the left tool shelf beside **Lens**, and **Make Mod Display** sits inside the right-hand **Marks and panel lines** group.
- **Mod Behaviors** in the Inspector attaches and stacks behaviors on any selected part, with live 3D viewport gizmos and animated overlays.
- **Systems › Volumes and modules › System Markers** lets you pin custom locations for the 9 canonical ship systems (`#osm1-x-sys-*` markers) so damage, status, and immersion mods align with your layout.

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
