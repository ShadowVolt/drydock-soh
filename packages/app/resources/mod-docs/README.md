# Drydock Mods

Mods and asset packs for [OpenShores](https://openshores.net) / Shores of Hazeron and [Drydock](https://github.com/ShadowVolt/drydock-soh) (API 1.3).

Drydock Mods supports two authoring tracks:

- **Data-Only Asset Packs** — Scaffold **Voice**, **Klaxon**, **3D Model Rig**, and declarative **Display** packs (and author `"npc"` expansion packs via `api/npc.schema.json`) with `tools/osm-sdk.mjs`, convert skeletal assets with `convert-glb` / `compile-anim`, test live via Drydock's **Mods Manager › Advanced › Dev Mod Folders**, and optionally bundle signed packs inside `.SoH` ships.
- **Code Mods (C99 / C++17)** — Write a mod once against `api/osm.h` using `tools/osm-sdk.mjs` (or `kit/build.sh`). Non-mixin code mods run as a single portable `.wasm` file (`wasm` or `preview` in `mod.json`) in **both** the OpenShores hook (Windows and Linux, sandboxed JIT runtime) and Drydock Preview — or ship native `.dll`/`.so` builds alongside `.wasm`. Native [mixins](docs/mixins.md) (`"uses": ["mixins"]`) stay native-only and first-class. Code mods can also declare placeable `objects[]` and attachable `behaviors[]` in `mod.json` so Drydock exposes them natively across Furnish, Model, Surface, Outliner, Inspector, and 3D viewport overlays.

## Platforms

| Target | Artifact | Manifest Field | Runtime |
|---|---|---|---|
| Portable WebAssembly (default for non-mixin code mods) | `<id>.wasm` | `wasm` (or `preview`) | wasi-sdk 25+ (`wasm32-wasip1`, `osm` imports only) — runs in OpenShores (Windows & Linux) and Drydock Preview |
| Windows native (mixins & native-only mods) | `<id>.dll` | `native` | MinGW-w64 GCC 11+ (static runtime, x86_64) |
| Linux native (mixins & native-only mods) | `<id>.so` | `native_linux` | GCC 11+ x86_64 (`-fPIC -fvisibility=hidden`) |
| Data-only asset packs | JSON + `.ogg`/`.wav`/`.osmm`/`.osma`/`.png` | `native: null`, `preview: null` | Hook + Drydock Preview |

Non-mixin code mods run their `.wasm` file by default in OpenShores inside a fail-closed sandbox (`256 MiB` memory cap, per-call timeout watchdog, all 103 API 1.3 calls). Set `DRYDOCK_PREFER_NATIVE=1` to run a dual-shipped mod's native binary for comparison. Mods compiled against `api/osm.h` never call the game's internal code directly. A new client build requires an updated hook and no mod rebuild (engine-hooking [mixins](docs/mixins.md) are the explicit opt-in exception).

## Quick Start

### Data-Only Asset Pack (zero compilers)

```bash
# 1. Scaffold a pack template (voice-pack, klaxon-pack, model-pack, or display-pack)
node tools/osm-sdk.mjs init display-pack ./my-displays --id mydisplays --name "My Displays"

# 2. Edit displays.json / assets, then validate schemas, hashes, and budgets
node tools/osm-sdk.mjs validate ./my-displays

# 3. Export a deterministic .zip release archive (or add the folder under Mods Manager › Advanced › Dev Mod Folders to test live)
node tools/osm-sdk.mjs pack ./my-displays --out ./dist/mydisplays-1.0.0.zip
```

### Code Mod (`osm-sdk.mjs`)

```bash
# 1. Scaffold a starter mod (includes CI workflow .github/workflows/build-mod.yml)
node tools/osm-sdk.mjs init custom-object ./my-fx --id myfx --name "My Effects"

# 2. Build available targets (.dll, .so, .wasm) and refresh SHA-256 hashes in mod.json
node tools/osm-sdk.mjs build ./my-fx

# 3. Validate manifest, sub-schemas, tag prefixes, hashes, caps, and WASM imports/exports
node tools/osm-sdk.mjs validate ./my-fx

# 4. Create a deterministic .zip release archive and print its SHA-256 + catalog snippet
node tools/osm-sdk.mjs pack ./my-fx --out ./dist/myfx-1.0.0.zip

# 5. Pack a Blender .glb directly into a validated model pack, or convert to .osmm v2 + .osma clips
node tools/osm-sdk.mjs model-pack ./crane.glb --out ./crane --id crane --name "Crane" --once swing@gear
node tools/osm-sdk.mjs convert-glb ./rig.glb --out ./rig.osmm --anims ./anims
node tools/osm-sdk.mjs compile-anim ./idle.json --out ./anim_idle.osma
```

You can also build the built-in kit mods directly:

```bash
# Build all kit mods for every auto-detected toolchain
kit/build.sh

# Build a single mod or restrict targets
TARGETS=dll,wasm kit/build.sh kit/empty
```

## Documentation Handbook

| Guide | What It Covers |
|---|---|
| [Getting Started](docs/getting-started.md) | First 10 minutes for data-only asset pack and C/C++ mod authors, Drydock Dev Mod Folders, Preview, and Play with Mods |
| [OSM API 1.3 Reference](docs/osm-api.md) | Complete reference for `api/osm.h`: lifecycle (`osm_ship_draw`, `osm_world_tick`, `osm_building_draw`), ship state (`ship_structure`), systems, stations, contacts, all 28 events, panels, live viewscreens, holograms, audio (`osm_sound_play_in`, `AMBIENT`/`CHATTER`), music, particles, lights, tagged parts (`group[128]`), combat, star map, GPU-instanced actors, ship/city/world navigation, server actors, dialogue UI, persistent `osm_store_*`, packs, and budgets |
| [Manifest, Objects & Tags](docs/manifest-and-objects.md) | `mod.json` (`default_enabled`, `runtime_hidden`, `"npc"` packs), `uses`, `options[]`, `displays[]`, declarative `objects[]` and `behaviors[]` (12 icons, 9 gizmos, 9 param types), `#osm1-x-<mod.id>-` prefix, 9 system markers, and the 127-byte UTF-8 tag budget |
| [Asset Packs](docs/asset-packs.md) | Voice (19 events), Klaxon (7 events), Models (`.osmm` v1/v2 skeletal rigs, `.osma` clips, PNG textures, per-node pivots), NPC Expansion Packs (`npc-pack.json`, 39 flat starter assets, vanilla vacsuit/armor defaults), Displays (`displays.json`, 7 widgets, telemetry placeholders, holograms), and `DRMODPK\x1a` `.SoH` bundling |
| [`.osmm` & `.osma` Formats](docs/osmm-and-osma.md) | Guide for people: models, rigs and clips from Blender into Preview. Then the full binary specifications, coordinate/skinning math, 61 canonical `DpBody` bone slots, budgets, `convert-glb` / `compile-anim` authoring workflow, and JS/C API usage for `.osmm` v1/v2 meshes and `.osma` animations |
| [Mixins](docs/mixins.md) | `api/osm_native.h`, symbol fingerprinting with `tools/fingerprint.mjs`, `order`, `alone`, multi-build compatibility, and Preview behavior |
| [Packaging & Signing](docs/packaging-and-signing.md) | Testing in Preview & OpenShores, deterministic `.zip` layout, P-256 signing (`tools/sign.mjs`), catalog submission (`api/index.schema.json`), and RFC1918 local server allowlist |

## Starter Templates

Scaffold any of the 9 templates with `node tools/osm-sdk.mjs init <template> <target-dir>`:

| Template | Track | Description |
|---|---|---|
| `templates/display-panel/` | Code Mod | Flat hull-mounted 2D telemetry display (`#osd1-*`) |
| `templates/hologram/` | Code Mod | 3D hologram projection over a level face |
| `templates/ship-fx-audio/` | Code Mod | Ship-level particles, dynamic lights, `osm_ship_draw`, and 3D audio |
| `templates/custom-object/` | Code Mod | Declarative `objects[]` item using `#osm1-x-<mod.id>-`, `osm_parts_tagged`, and `osm_particles_emit` |
| `templates/voice-pack/` | Asset Pack | Data-only computer voice pack (`voice.json`, 19 event slots) |
| `templates/klaxon-pack/` | Asset Pack | Data-only bridge klaxon and SFX pack (`klaxon.json`, 7 event slots) |
| `templates/model-pack/` | Asset Pack | Data-only 3D rigged part pack (`models.json`, `OSMM` v1 meshes, PNG textures) |
| `templates/display-pack/` | Asset Pack | Data-only declarative screen/hologram pack (`displays.json`, 7 widgets) |
| `templates/mixin/` | Code Mod | Native engine hook example using `osm_native.h` and `OSM_BEFORE` |

Code-mod templates also include `templates/.github/workflows/build-mod.yml` for cross-compiling `.dll`, `.so`, and `.wasm` builds in GitHub Actions.

## Repository Layout

| Path | Contents |
|---|---|
| `api/` | C/C++ headers (`osm.h`, `osm_native.h`, `osm_preview.c`), `manifest.md`, `osma.md`, and JSON Schemas (`manifest`, `displays`, `models`, `voice`, `klaxon`, `npc`, `index`) |
| `cases/` | Cross-repo test vectors (`layout.json`, `tags.json`, `events.json`, `ships.json`, `hull.json`) shared by the hook and Drydock |
| [`docs/`](docs/) | Offline-ready mod authoring handbook |
| `examples/mixin/` | Minimal mixin example logging ship alert changes |
| `examples/samplerig/` | Annotated `.osmm` v2 skeletal rig + `.osma` clip example |
| `hook/` | OpenShores client hook for Windows and Linux (embeds Wasmtime Cranelift JIT) |
| `kit/` | Built-in kit mods (`displays`, `announcer`, `part-fx`, `immersion`, `voice-default`, `immersive-npcs`, `drydock-client`, `empty`) and `build.sh` |
| `templates/` | 9 starter mod & asset pack templates plus GitHub Actions CI workflow |
| `tests/` | ABI layout, JSON Schema, Blender conversion, rig playback, and `same-draws` cross-runtime parity tests |
| `tools/` | CLI tools: `manifest.mjs`, `sign.mjs`, `fingerprint.mjs`, `convert.mjs`, `model-pack.mjs`, `standard-body.mjs`, `synth-audio.mjs`, and `osm-sdk.mjs` |

## License

MIT, with parts under the Shores of Hazeron License, MinHook under BSD 2-Clause, and Wasmtime under Apache-2.0 with LLVM Exception. See `LICENSE` and `NOTICE`.
