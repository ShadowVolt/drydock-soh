<div align="center">

<img src="packages/app/build/icon/png/128x128.png" alt="Drydock" width="96" height="96" />

# Drydock

**A free, open-source spacecraft designer and modding suite for [OpenShores](https://openshores.net) / Shores of Hazeron.**

Model hulls, sculpt & furnish interiors, texture surfaces, configure systems & crew, add live ship mods, and walk or fly your ship before exporting a ready-to-play `.SoH` file for the game.

[**Download Latest Release**](https://github.com/ShadowVolt/drydock-soh/releases/latest) · [Getting Started](docs/getting-started.md) · [Guide](docs/guide/README.md) · [Drydock Mods](https://github.com/ShadowVolt/drydock-mods) · [Development/Building](docs/development.md) · [Issues](https://github.com/ShadowVolt/drydock-soh/issues)

</div>

---

<p align="center">
  <img src="docs/pictures/hero-preview.webp" alt="Drydock Preview showing a spacecraft with shields raised orbiting a planet" width="100%" />
</p>

## What is Drydock?

Drydock is a full-fledged replacement for SoH's original ship designer, built around five dedicated workspaces — **Model**, **Surface**, **Interior**, **Systems**, and **Launch** — plus a live **Preview Mode** and an integrated **OpenShores Mod Manager** (OSM API 1.3). A built-in checks engine validates your ship against the game's real collision, gravity, crew-pathing, hull-volume, and blueprint-size rules before you export.

It's designed for use by anyone, regardless of prior experience in 3D modeling or CAD (cough cough the game's designer). For AI-assisted building, Drydock includes an MCP server (`Drydock.mcpb`) and an optional built-in **Claude Code / Antigravity** pane (disabled unless you turn it on).

Spacecraft only for now; buildings are not supported yet. (Planned for later!)

## Highlights

- **Hull & Detail Modeling (`Model`):** Lofted cross-sections, push/pull, bevel, inset, loop & knife cuts, boolean holes/pockets, shrinkwrap hull wrapping, 3D canopy windows, conform-to-surface, live symmetry & linked duplicates, local orientation frames, reference images, interchangeable part types (in-place conversion & face extraction), a unified **Collections & Rooms** Scene Outliner, **OBJ / glTF / GLB / STL** import, and **OBJ / GLB** export.
- **Surfaces & Texturing (`Surface`):** Trim sheets, UV mapping/packing/stitching, layered texture painting (with GIMP/Krita/Paint.NET workflow support), decals, emblems, hull lettering, panel lines & plates, and automatic 15-slot texture palette packing.
- **Interiors & Moving Parts (`Interior`):** Pull rooms, hallways, platforms, ledges, stairs, and lifts at any angle or gravity direction; step inside rooms and directly edit **Hull Interior** walkable-space meshes with 3D handles; build animated doors, ramps, hatches, landing gear, and custom turrets; pair stations explicitly; bake room lighting; and reuse furniture and rooms from the **Prop & Room Library**.
- **Systems & Finalize (`Systems` & `Launch`):** Live volume and module budgets, weapon bays/turrets, custom mod system markers, **NPC Crew** count override (`0–120` or **Auto**), automated ship and crew-path checks, `.SoH` mod-pack bundling, and **Finalize** for the game.
- **Live Preview & Test Fight (`Preview`):** Walk aboard your ship (with your first-person character body, creature flying, and a stamina bar HUD), test doors, lifts, and landing gear, fly in space and atmosphere, run a live **Test Fight** against another ship, and preview live mod displays, 3D holograms, animated parts, dynamic lights, particles, 3D audio, and opt-in live NPCs.

## Modding & OpenShores Mods (OSM API 1.3)

Drydock includes a modding workflow for OpenShores, backed by the companion **[ShadowVolt/drydock-mods](https://github.com/ShadowVolt/drydock-mods)** repository:

- **Works out of the box:** Release packages bundle the dual-platform OpenShores mod loader (`drydockmods.dll` for Windows x64, `libdrydockmods.so` for Linux x64) and **7 bundled kit mods**: `drydock-client` (enabled by default; QoL, designer/hull-volume fixes, and Linux native Wayland mouse-look) plus 6 opt-in kit mods disabled by default until enabled in the Mod Manager (`displays`, `announcer`, `immersion`, `part-fx`, `voice-default`, and `immersive-npcs`). Standalone source checkouts pick up the loader via `DRYDOCK_MODS_REPO` or a sibling `drydock-mods` checkout.
- **Portable WebAssembly mods:** Non-mixin mods run single-file `.wasm` binaries by default in both OpenShores's sandboxed runtime (256 MiB memory cap, per-call watchdog timeout, fail-closed) and Drydock Preview. Mixin mods stay native-only. Set `DRYDOCK_PREFER_NATIVE=1` to run native binaries for dual-shipped non-mixin mods during diagnostics.
- **Built-in Mod Manager & Play with Mods:** Detects your OpenShores install automatically (including `bin/OpenShores` on Linux; **Browse…** selects another path), sets per-mod options and display ownership, and launches through **Play with Mods** or **Play Without Mods**. On Linux, Drydock runs natively on Wayland and offers **Use XWayland (X11)** under **Tools › Mods… › Advanced › Linux Display**. Unsigned mods and **Dev Mod Folders** run only in Preview and on allowlisted RFC1918 local servers.
- **Authoring tools & animated rigs:** Place mod displays, lights, and custom objects from **Interior › Furnish › Mods**, **Model › Shift+A › Mod Object…**, and **Surface › Detailing** (**Make Mod Display** / **Make Mod Light**). Stack behaviors in the Inspector's **Mod Behaviors** section, preview 3D gizmos and skeletal `.osmm` v2 rigs with `.osma` clips, bundle signed asset packs in `.SoH` ships, and read the offline **Help › Mod Authoring Guide**.

## Screenshots

| | |
| :---: | :---: |
| <img src="docs/pictures/guide/sections.webp" alt="Lofted hull and cross-section editor in Drydock" width="100%" /><br/>**Hull Modeling Suite**<br/>Push, pull, bevel, cut, and loft hulls from cross-sections with live symmetry, local frames, and reference images. | <img src="docs/pictures/guide/rooms.webp" alt="Interior rooms pulled by hand" width="100%" /><br/>**Interior Creation Tools**<br/>Pull rooms, hallways, ledges, stairs, and lifts at any gravity direction, or edit Hull Interior walkable meshes directly. |
| <img src="docs/pictures/guide/landing-gear.webp" alt="Folding landing gear animation timeline" width="100%" /><br/>**Moving Parts & Turrets**<br/>Build animated doors, ramps, hatches, folding landing gear, and custom turrets with live previews. | <img src="docs/pictures/surface-texturing.webp" alt="Drydock Surface workspace showing a 22-strip trim sheet, 3D face highlighting, and texture palette" width="100%" /><br/>**Surface & Texturing**<br/>Assemble trim sheets, paint layered textures, place decals/lettering, map UVs, and auto-pack the 15-slot palette. |

## Download

Grab the latest build from **[GitHub Releases](https://github.com/ShadowVolt/drydock-soh/releases/latest)**:

- **Windows (64-bit):** `Drydock-<version>-setup.exe` (per-user installer) or `Drydock-<version>-win.zip` (portable). Builds are unsigned, so Windows SmartScreen may ask for **More info → Run anyway** on first launch.
- **Linux (64-bit):** `Drydock-<version>-linux.AppImage` or `Drydock-<version>-linux.tar.gz`.
- **AI / MCP Extension:** `Drydock.mcpb` for Claude Desktop (plus built-in optional Claude Code / Antigravity pane).

Drydock collects no telemetry, logs, or ship files. An optional once-daily GitHub release check (verified with Ed25519 signatures) can be turned off on the start page or in Preferences.

## Documentation

- **[All Documentation](docs/README.md)** — full index of user guides, modding docs, and developer references.
- **[Getting Started](docs/getting-started.md)** — build and fly a small ship from an empty file (also available offline in **Help**).
- **[Drydock Guide](docs/guide/README.md)** — workspace reference and [troubleshooting](docs/guide/README.md#problems).
- **[Drydock Mods & OSM API 1.3](https://github.com/ShadowVolt/drydock-mods)** — modding SDK, starter templates, schemas, and authoring handbook (also offline in **Help › Mod Authoring Guide**).
- **[Blender Workflow](docs/blender-workflow.md)** — bringing meshes from Blender into Drydock.
- **[AI Assistant Pane](docs/claude-pane.md)** — optional built-in Claude Code & Antigravity integration.
- **[Development / Building](docs/development.md)** — Rust/WASM core, Electron app, packaging, and automated tests.

Sidenote: A lot of the extra docs in `docs/` exist to document exact game rules and invariants for automated workflows. Bear with me while the user-facing docs keep growing!

## License

Drydock is licensed under the **[MIT License](LICENSE)**. Bundled game assets and ported game rules are under the Shores of Hazeron License; bundled OpenShores mod loader / kit mod third-party components and all other credits are listed in **[NOTICE](NOTICE)**.

Drydock is an unofficial community tool and is not affiliated with OpenShores or Hazeron Freehold LLC.

## AI Disclosure

Drydock is designed, directed, and reviewed by its author, with substantial portions of the code, tests, and documentation written with the assistance of AI coding agents.
