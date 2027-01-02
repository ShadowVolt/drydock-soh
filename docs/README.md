# Drydock Documentation

Index of user guides, modding docs, AI assistant guides, and contributor references for Drydock.

## Start Here

- [Getting Started](getting-started.md) — build, furnish, and fly your first ship from an empty file (also offline in **Help**).
- [Drydock Guide](guide/README.md) — workspace reference and [troubleshooting](guide/README.md#problems) (also offline in **Help**).
- [Mods and Play with Mods](guide/mods.md) — Mod Manager, bundled loader and signed kit mods, mod objects and displays, and Dev Mod Folders.
- [Outliner and Parts](guide/outliner-and-parts.md) — unified Collections & Rooms Scene Outliner, room ownership, interchangeable part types, and explicit station pairing.
- [Feedback and Bug Reports](try-a-build.md) — what to test, how to gather diagnostics, and where to file issues.

## Workspaces & Workflows

- [Hull Shape](guide/hull-shape.md) — segments, rings, knife cuts, proportional edits, and deformations.
- [Rooms](guide/rooms.md) — rooms, hallways, platforms, **Step inside a room**, and **Hull Interior** walkable-space editing.
- [Marks and Displays](guide/marks-and-displays.md) — hull lettering, emblems, drawn screens, live station screens, and mod displays.
- [Texturing](texturing.md) — step-by-step material, UV, and trim-sheet workflow.
- [Blender Workflow](blender-workflow.md) — modeling a hull in Blender and importing it into Drydock.
- [Building Guide](building-guide.md) — optional in-app checklist and local usage log for larger builds.
- [Preview](guide/preview.md) — walking, flying, crew orders, live mods, and [Test Fight](guide/test-fight.md).
- [Finalize](guide/finalize.md) — final validation, `.SoH` mod-pack bundling, and exporting ships to OpenShores.

## Modding (OSM API 1.3)

- [Mods and Play with Mods](guide/mods.md) — installing, placing, bundling, portable WebAssembly mods, animated `.osmm` v2 rigs, and testing mods inside Drydock.
- [Drydock Mods on GitHub](https://github.com/ShadowVolt/drydock-mods) — the osm.h header, JSON schemas, the osm-sdk CLI, 9 starter templates, dual-platform hook loader, and the full authoring handbook (also offline under **Help › Mod Authoring Guide**).

## AI Assistance & MCP

- [AI Assistant Pane](claude-pane.md) — optional built-in **Claude Code** and **Antigravity** pane inside Drydock.
- [AI Assistant & MCP Tools](claude-tools.md) — full MCP tool reference and standalone `drydock-files` server setup.

## Contributing & Internals

- [Build and Change Drydock](development.md) — prerequisites, build commands, packaging, release signing, bundled mod resources, and licenses.
- [Core](core.md) — Rust/WASM core architecture and build steps.
- [Add to the Core](add-to-the-core.md) — adding edits, queries, and checks in Rust.
- [Core Library and CLI](library.md) — checks, import, hull tools, and the `soh` command line.
- [Testing](testing.md) — unit, fixture, smoke, and performance test suites.
- [Render Parity Check](parity-check.md) — comparing the viewport shader against the core renderer.
- [What Drydock Can Do](what-drydock-can-do.md) — generated catalog of edits and actions.
