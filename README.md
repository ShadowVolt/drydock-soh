<div align="center">

<img src="packages/app/build/icon/png/128x128.png" alt="Drydock" width="96" height="96" />

# Drydock

**A free, open-source spacecraft designer for [OpenShores](https://openshores.net) / Shores of Hazeron.**

Model hulls, sculpt & furnish interiors, texture surfaces, set up the system and crew features, and walk or fly your ship before exporting a fully-functional `.SoH` file for the game.

[**Download Latest Release**](https://github.com/ShadowVolt/drydock-soh/releases/latest) · [Getting Started](docs/getting-started.md) · [Guide](docs/guide/README.md) · [Development/Building](docs/development.md) · [Issues](https://github.com/ShadowVolt/drydock-soh/issues)

</div>

---

<p align="center">
  <img src="docs/pictures/hero-preview.webp" alt="Drydock Preview showing a spacecraft with shields raised orbiting a planet" width="100%" />
</p>

## What is Drydock?

Drydock is intended to be a full-fledged replacement for SoH's original designer. It has several workspaces for different aspects of the design process: Modeling, Surfaces/textures, Interiors, and Systems. It even has a robust system of checks to help you make sure your ship doesn't run into any unexpected issues, particularly with the game's actual collision, gravity, crew-pathing, and blueprint-size rules.

It's designed for use by anyone, regardless of one's prior experience in 3D modeling or CAD (cough cough the game's designer). To accommodate this, there is built-in support for AI workflows through a MCP server; primarily designed for use with Claude, but it still works with most other modern AI models.

## Screenshots:

| | |
| :---: | :---: |
| <img src="docs/pictures/guide/sections.webp" alt="Lofted hull and cross-section editor in Drydock" width="100%" /><br/>**Hull Modeling Suite**<br/>Push, pull, bevel, cut, and loft hulls from sections with live symmetry and reference images. | <img src="docs/pictures/guide/rooms.webp" alt="Interior rooms pulled by hand" width="100%" /><br/>**Interior Creation Tools**<br/>Pull walls into bays, hallways, ledges, stairs, and lifts at any angle or gravity direction. |
| <img src="docs/pictures/guide/landing-gear.webp" alt="Folding landing gear animation timeline" width="100%" /><br/>**Moving parts!**<br/>Tools for making (sort-of) animated doors, ramps, hatches, and landing gear. | <img src="docs/pictures/surface-texturing.webp" alt="Drydock Surface workspace showing a 22-strip trim sheet, 3D face highlighting, and texture palette" width="100%" /><br/>**Surface/texturing**<br/>Drydock has tools for editing, assembling, mapping UVs, and setting up trim sheets; as well as automatic palette packing for optimal texture slot usage. |

When you're done, walk aboard and fly your ship in Preview Mode, just like in the game!

Additionally: live **Systems** volume and module budgets, **OBJ / glTF / STL** import, a reusable **Prop & Room Library**, a built-in **Mod Manager** and OpenShores mod support (bundled mod loader and signed kit mods, API 1.2, live Preview, first-class mod objects/displays/behaviors, and Play with Mods), one-click **Finalize** for the game, and optional **[Claude Code](docs/claude-pane.md)** integration (disabled unless you turn it on). Spacecraft only for now; buildings are not supported yet. (But are planned for later!)

## Download

Grab the latest build from **[GitHub Releases](https://github.com/ShadowVolt/drydock-soh/releases/latest)**

- **Windows (64-bit):** `Drydock-<version>-setup.exe` (per-user installer) or `Drydock-<version>-win.zip` (portable). Builds are unsigned, so Windows SmartScreen may ask for **More info → Run anyway** on first launch.
- **Linux (64-bit, experimental):** `Drydock-<version>-linux.AppImage` or `Drydock-<version>-linux.tar.gz`.

Drydock collects no telemetry, logs, or ship files. An optional once-daily GitHub release check can be turned off on the start page or in Preferences.

## Documentation

- **[Getting Started](docs/getting-started.md)** - build and fly a small ship from an empty file (also offline in **Help**).
- **[Drydock Guide](docs/guide/README.md)** - General reference and [troubleshooting](docs/guide/README.md#problems).
- **[Development/Building](docs/development.md)** - Rust/WASM core, Electron app, and automated tests.

Sidenote: A lot of the docs present in the repo are here in support of teaching AI what does and doesn't work. Bear with me until I can get it all properly readable later :)

## License

Drydock is licensed under the **[MIT License](LICENSE)**. Bundled game assets and ported game rules are under the Shores of Hazeron License; see **[NOTICE](NOTICE)** for full third-party credits and licenses.

It is an unofficial community tool, which is not affiliated with OpenShores or Hazeron Freehold LLC.
