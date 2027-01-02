# Getting Started

This guide takes you from zero to a working mod or asset pack in about ten minutes, whether you are creating data-only asset packs with `tools/osm-sdk.mjs` or writing C/C++ code, and testing live via Drydock's Dev Mod Folders.

---

## Track 1: Data-Only Asset Packs (Zero Compilers)

No compiler is required for **Voice**, **Klaxon**, **3D Model Rig**, or **Display** packs.

1. **Scaffold a Pack Template (or Pack a `.glb` Directly)**
   For a static or animated 3D model exported from Blender (`.glb`), `model-pack` builds a validated model pack in one command:
   ```bash
   node tools/osm-sdk.mjs model-pack ./crane.glb --out ./crane --id crane --name "Crane" --once swing@gear
   ```
   Or scaffold any of the four starter templates with `init`:
   ```bash
   node tools/osm-sdk.mjs init voice-pack ./my-voice --id myvoice --name "My Voice"
   # Or: klaxon-pack, model-pack, display-pack
   ```
   - **Voice Pack** — 19 ship-computer spoken events (`.ogg` or `.wav`).
   - **Klaxon Pack** — 7 bridge alarm and SFX events (`.ogg` or `.wav`).
   - **3D Model Rig Pack** — static `.osmm` v1 models with node pivots/motions/lights, or skeletal `.osmm` v2 rigs with `.osma` clips and triggers (see `examples/samplerig/`). From Blender to Preview: [`.osmm` Models & `.osma` Animations](osmm-and-osma.md).
   - **Display Pack** — declarative 2D screens and 3D holograms built from 7 widgets, telemetry placeholders, and multi-look palettes.
   - **NPC Expansion Pack (`pack_type: "npc"`)** — flat-folder `npc-pack.json` packs overriding or extending species, outfits, dialogue, rigs, props, `.osma` clips, and ambient audio (see [Asset Packs](asset-packs.md)).

2. **Choose a Pack ID**
   - Voice, Klaxon & NPC IDs: lowercase letters, digits, and hyphens (`^[a-z][a-z0-9-]{1,39}$`).
   - **Models** & **Displays** IDs: lowercase letters and digits only, **no hyphens** (`^[a-z][a-z0-9]{1,39}$`). Display pack IDs cannot be `anim`, `light`, `model`, `x`, or `sys`.

3. **Author and Validate Budgets**
   Edit the pack's JSON definition and assets, then validate live against the JSON schemas in `api/` and budget limits (`4 MiB` per file, `32 MiB` per pack, `512` files max, and `50,000` tris per skeletal rig / `200,000` tris per model pack):
   ```bash
   node tools/osm-sdk.mjs validate ./my-voice
   ```

4. **Test Live in Drydock**
   - Open **Mods Manager › Advanced › Dev Mod Folders**, add your pack folder, and click **Validate & Reload All**.
   - Open a ship in Drydock:
     - Place **Displays** or **Model Rigs** from **Interior › Furnish › Mods** (8th shelf button) or **Model › Add → Mod Object…** (`Shift+A`).
     - Turn an existing hull face into a mod display or light via **Surface › Make Mod Display** or **Make Mod Light**.
     - Inspect or stack behaviors on any selected part in the Inspector's **Mod Behaviors** section.
     - Pin custom coordinates for the 9 canonical ship systems in **Systems › Volumes & Modules**.
     - Set a ship design's default ambient crew count (`0`–`120` or `Auto`) in **Ship Properties › NPC Crew**, which manages the `#osm1-x-immersive-npcs-crew-n{count}` design tag for `immersive-npcs`.
   - Click **Preview** to see live telemetry, animated rigs, and display packs running in the ship.

5. **Package or Bundle**
   - Run `node tools/osm-sdk.mjs pack ./my-voice --out ./dist/myvoice-1.0.0.zip` to build a deterministic shareable archive.
   - Bundle **signed** packs inside a `.SoH` file's `DRMODPK\x1a` chunk (up to `25 MB` per ship) via **Launch › Ship Mods & Bundled Packs**.

---

## Track 2: Code Mods (C99 / C++17)

### Prerequisites

| Tool | Purpose | Required For |
|---|---|---|
| Node.js 18+ | Runs `tools/osm-sdk.mjs`, `tools/sign.mjs`, and `kit/check-build.mjs` | All builds & validation |
| wasi-sdk 25+ (`WASI_SDK`) | Compiles portable `<id>.wasm` | Single-file non-mixin mods (OpenShores Windows/Linux + Drydock Preview) |
| MinGW-w64 GCC 11+ (`MINGW_BIN`) | Compiles Windows `<id>.dll` | Windows mixins and optional native builds |
| GCC 11+ x86_64 (`LINUX_CXX`/`LINUX_CC`) | Compiles Linux `<id>.so` | Linux mixins and optional native builds |

For non-mixin mods, `wasi-sdk` alone is enough to build one portable `.wasm` binary (`"native": null, "native_linux": null, "preview": null, "wasm": "<id>.wasm"`) that runs in both OpenShores (Windows and Linux) and Drydock Preview. Native `.dll`/`.so` compilers are only required for mixin mods (`"uses": ["mixins"]`) or native-only builds. Missing compilers are skipped during `osm-sdk build`; you can cross-compile all targets in CI using the included GitHub Actions workflow (`templates/.github/workflows/build-mod.yml`).

### Scaffold, Build, Validate, and Pack

```bash
# Scaffold a custom-object mod (declares objects[] + #osm1-x-myfx- tag)
node tools/osm-sdk.mjs init custom-object ./myfx --id myfx --name "My Effects"

# Build every target whose compiler is installed and refresh mod.json file hashes
node tools/osm-sdk.mjs build ./myfx

# Run full validation (manifest schema, tag prefix rules, sub-schemas, SHA-256, caps, WASM imports/exports)
node tools/osm-sdk.mjs validate ./myfx

# Produce a deterministic .zip release archive and print its SHA-256 and catalog snippet
node tools/osm-sdk.mjs pack ./myfx --out ./dist/myfx-1.0.0.zip
```

Available templates for `init`:

- Code mods: `display-panel`, `hologram`, `ship-fx-audio`, `custom-object`, `mixin`
- Asset packs: `voice-pack`, `klaxon-pack`, `model-pack`, `display-pack`

### Minimal Mod Source

Every code mod includes `api/osm.h` and defines `#define OSM_MAIN` in exactly one translation unit:

```c
#define OSM_MAIN
#include "osm.h"

int osm_mod_start(void) {
  osm_log("hello from my mod");
  return 1; /* return 0 to abort loading */
}

void osm_mod_stop(void) {}

OSM_NO_DISPLAYS
OSM_NO_EVENTS
```

If you implement `osm_ship_draw(OsmShip ship, double seconds)` for ship-level effects (even on ships with no `#osd1-` faces), define `#define OSM_HAS_SHIP_DRAW` before `#include "osm.h"`.

### Building Kit Mods Directly

To build the built-in mods in `kit/` (such as `displays`, `part-fx`, `immersion`, `announcer`, `voice-default`, `immersive-npcs`, `drydock-client`, or `empty`):

```bash
# Build everything for auto-detected toolchains
kit/build.sh

# Build a single mod for Windows DLL + portable WASM only
TARGETS=dll,wasm kit/build.sh kit/part-fx

# Build a single portable WASM-only target
TARGETS=wasm kit/build.sh kit/part-fx
```

Built outputs land in `build/mods/<id>/` and are checked with `kit/check-build.mjs` to guarantee that non-mixin mods only import `kernel32.dll`/`msvcrt.dll` on Windows and only import functions from module `"osm"` in WebAssembly.

---

## Live Iteration with Dev Mod Folders

Instead of reinstalling a `.zip` after every edit, register your working folder once in Drydock:

1. Open **Mods Manager › Advanced**.
2. Under **Dev Mod Folders**, add the parent folder containing your mod directory (or the mod folder itself).
3. Click **Validate & Reload All** after rebuilding. Drydock displays each mod's status (`OK`, `Unsigned`, or exact field-level errors) and immediately refreshes:
   - The **Editor** (`ModFeatureRegistry`, Furnish › `Mods`, Model `Add → Mod Object…`, Surface tools, Inspector cards, Outliner badges)
   - **3D Viewport Mod Overlays** (gizmos, live motion playback, rig meshes)
   - Active **Preview** workers (reloading `.wasm` and asset packs live)

---

## Testing in Preview and Play with Mods

- **Drydock Preview**: Runs your `.wasm` (`wasm` if set, otherwise `preview`) or data-only pack against sample or live ship telemetry, including **unsigned** mods and Dev Mod Folders. Preview uses the same `osm.h` ABI and limits as the client hook.
- **Play with Mods**: Launches the OpenShores client with your active mods and passes configured Dev Mod Folders via the `DRYDOCK_DEV_MODS_DIRS` environment variable (path-separator delimited). Non-mixin mods run their `.wasm` binary by default in the hook's fail-closed sandbox (`256 MiB` linear memory cap, `2 s` start timeout, `1 s` callback timeout); mixin mods always load native `.dll`/`.so`. Set `DRYDOCK_PREFER_NATIVE=1` when launching OpenShores to run a mod's native binary instead when it ships both `.wasm` and `.dll`/`.so`.
- **Safety boundary**: Unsigned mods and Dev Mod Folders are strictly **local-only**—they run in Drydock Preview and on private IPv4 addresses explicitly allowlisted in `mods.json` `servers` (RFC1918). They are never allowed on public multiplayer servers.

---

## Linux Wayland

- **Native Wayland mouse-look**: The built-in `drydock-client` mod enables native Wayland pointer lock and relative mouse motion on compositors that support `zwp_pointer_constraints_v1` and `zwp_relative_pointer_manager_v1` (enabled by default via its `wayland-mouse-look` option).
- **XWayland fallback**: On compositors without `zwp_pointer_constraints_v1`, enable **Use XWayland (X11)** in **Mods Manager › Advanced › Linux Display** (or launch OpenShores with `QT_QPA_PLATFORM=xcb`).

---

## Next Steps

- Look up every function, struct, event, and budget in [OSM API 1.3 Reference](osm-api.md).
- Declare placeable objects and Inspector controls in [Manifest, Objects & Tags](manifest-and-objects.md).
- Deep-dive into data-only packs and `.SoH` bundling in [Asset Packs](asset-packs.md).
- Ship a signed release archive in [Packaging & Signing](packaging-and-signing.md).
