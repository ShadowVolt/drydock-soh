# Mods and Play with Mods

Drydock includes a built-in **Mod Manager**, bundles the dual-platform OpenShores mod loader (`drydockmods.dll` on Windows x64, `libdrydockmods.so` on Linux x64), and ships with 6 signed kit mods ready to use out of the box.

## Mod Manager and Play with Mods

Open the **Mod Manager** from the Welcome screen or from **Tools › Mods…**.

- **Bundled loader:** Drydock automatically seeds and upgrades the native mod loader in its managed mods folder (`drydockmods.dll` on Windows, `libdrydockmods.so` on Linux).
- **Bundled signed kit mods:** `displays` (unified 2D and 3D ship displays and holograms), `announcer` (computer voice callouts and alert klaxons), `immersion` (combat light flickers, alert tinting, explosions, and plasma fires), `part-fx` (animated tagged parts, fold-out displays, rigged models, and dynamic lights), `drydock-client` (OpenShores QoL and designer/hull-volume fixes), and `voice-default` (default ship computer voice pack).
- **OpenShores location:** Drydock auto-detects the default OpenShores executable path. Use **Browse…** in the Mod Manager to pick a different install.
- **Launching:** Click **Play with Mods** to launch OpenShores with your enabled mods and loader, or **Play Without Mods** to launch cleanly.
- **Options and display owners:** In the **Installed** tab, enable or disable individual mods, change player options, and choose which mod owns a display kind when more than one provides it.

## Placing mod objects, displays and lights

Mods that declare `objects[]`, `behaviors[]`, or `displays[]` integrate directly into Drydock's editing tools.

- **Interior › Furnish › Mods** (8th shelf button) places mod displays, rigged models, and custom objects inside a ship.
- **Model › Add → Mod Object…** (**Shift+A**) places mod objects anywhere in the ship.
- **Surface › Make Mod Display** and **Make Mod Light** turn existing hull or mesh faces into live displays or dynamic lights.
- **Mod Behaviors** in the Inspector attaches and stacks behaviors on any selected part, with live 3D viewport gizmos and animated overlays.
- **Systems** lets you pin custom positions for the 9 canonical ship systems (`#osm1-x-sys-*` markers) so damage, status, and immersion mods match your layout.

Display tags use `#osd2-` or `#osm1-<tag-id>-<kind>` (for example `#osm1-dd-status`). A part's game group name holds up to **127 UTF-8 bytes**. Drydock shows a live byte counter when you edit tags and keeps mod tags intact when you rename a room or move parts between rooms.

## Bundling packs in a ship

On the **Launch** tab, open **Ship Mods & Bundled Packs** to embed up to 25 MB of signed asset packs (`voice`, `klaxon`, `models`, or `displays`) into the `.SoH` file's `DRMODPK` chunk. Players who load the ship receive those packs with the design.

## Testing unsigned mods and Dev Mod Folders

1. Open **Mods Manager › Advanced › Dev Mod Folders**.
2. Add your working mod or asset-pack folder.
3. Click **Validate & Reload All** to check the manifest and reload Editor tools, 3D viewport overlays, and Preview live.

Unsigned mods and Dev Mod Folders are strictly local-only. They run in Drydock Preview and on private IPv4 (RFC1918) local servers listed in the allowlist (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`). OpenShores blocks outbound connections to public servers while any unsigned mod or dev folder is active.

## Authoring your own mods

Open **Help › Mod Authoring Guide** for the offline OSM API 1.2 handbook inside Drydock. For `api/osm.h`, JSON schemas, the zero-dependency `tools/osm-sdk.mjs` CLI, the 9 starter templates, and source code for the kit mods and loader, visit [Drydock Mods on GitHub](https://github.com/ShadowVolt/drydock-mods).

More on specific areas in [Marks and displays](marks-and-displays.md), [Volumes and modules](volumes-and-modules.md), [Preview](preview.md), and [Finalize](finalize.md).
