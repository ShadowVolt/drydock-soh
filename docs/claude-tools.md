# Claude Tools (MCP)

Drydock's MCP tools let Claude or any other MCP client work directly on `.SoH` designs:

- Open and save `.SoH` files.
- Run design checks and explain findings.
- Apply edits exposed by the [core library](library.md).
- Render views and inspect measurements.

Every edit is a single undo step, and every edit reply lists which check findings it added or cleared. Checks always include operator-placement notes (for example, an operator sitting on the floor, floating above it, or facing away from the screen), and edit diffs count those notes too.

`check` starts with whether the ship is ready for the game, followed by one line per cause ordered worst-first: blockers, gameplay problems, and visual issues. Each line includes its first problem number (for `explain_problem`), affected rooms, and auto-repair name if available. Findings invisible in play are summarized as a count.

Pass `details: true` to `check` to print every finding on its own line, plus an interior issue count and the five worst rooms with each room's first problem. Use `list_rooms` to inspect all rooms.

`check` hides findings the user ignored on the Launch tab, reporting only how many were ignored; pass `ignored: true` to view them. Claude cannot ignore findings, though it can explain how the user can.

## Tool list size

Clients that eagerly load every tool definition send the full catalog on every request. To stay compact:

- Structured inputs use terse type syntax in descriptions (for example, `{ part: int, faces?: 'all' | int[] }`).
- Verbose input documentation lives in `tool_help`, not inline.
- `tool_help` returns full details for a single tool—limits, edge cases, edit schemas for `apply_edits` and `run_script`, and texture generator options.
- Shared rules across all tools are declared once in server instructions.

The full tool catalog has a `< 230,000`-character budget (~50,000 tokens), enforced by `packages/tools/test/listing.test.ts` (around 230k characters live). Prefer a client with deferred tool loading:

- **Claude Code** defers loading by default, fetching only tool names and instructions until needed. See [Scale with MCP tool search](https://code.claude.com/docs/en/mcp#scale-with-mcp-tool-search).
- **Claude Desktop** exposes per-conversation loading: **Auto** (default) picks connectors automatically, while **On demand** searches for them. See [Manage Claude's tool access](https://support.claude.com/en/articles/13730515-manage-claude-s-tool-access). (It is not confirmed whether this setting covers desktop extensions.)
- **Claude API** loads all tools unless you set `defer_loading` in `mcp_toolset`'s `default_config` alongside a tool search tool. See [Tool search tool](https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool).

Drydock does not dynamically advertise tools via `notifications/tools/list_changed`, because [not all clients honor it](https://github.com/anthropics/claude-code/issues/88483).

## Files

`open_design` and `save_design` resolve relative paths against the project folder so the same path always targets the same file. All other tools (renders from `render_view`, scripts, reference images) resolve relative paths against the open design's folder—falling back to the project folder before a new design is saved or when the design lives outside the project folder. When reading, a missing file is also checked in the project folder. Every file-referencing reply returns absolute paths, and `get_design_summary` begins with `File:` and `Project folder:`. Access restrictions are unchanged; see [File access during a session](#file-access-during-a-session).

## Companion

Drydock stores metadata the game format lacks—tracked rooms and joints, station-set overrides, saved route probes, texture layer stacks, and the default Hull/Mesh choice for new shapes (see [Import and export](guide/import-and-export.md))—in a trailing block inside the `.SoH` file after the game data. `open_design` reads it, and `save_design` writes it atomically with the design. See [Lost work](guide/lost-work.md) for safety rules.

- **Ships saved outside Drydock.** Saving in another program omits the companion block. If a backup exists on disk, the desktop app prompts the user, and `open_design` reports what the backup holds (for example, "12 rooms and 3 named parts") plus its timestamp. On the standalone server, ask the user before calling `open_design` with `put_notes_back: true`; in the app, the user can also click **File › Restore Notes** later. Either action is one undo step.
- **Companions from a newer Drydock.** Opens with a warning, refuses room, joint, station-set, and probe edits, and preserves the existing companion block unchanged on save.
- **Legacy `.drydock.json` sidecars.** Older Drydock versions wrote a sidecar file beside the design. `open_design` reads it when no embedded block exists, and `save_design` migrates it into the `.SoH` file and renames the sidecar to `.drydock.json.old` (also renaming any unrelated sidecar at the target path so its entries cannot attach to the saved design by part ID).
- **Unreadable `.drydock.json` files.** Left untouched on disk; Drydock refuses the same tracked edits until you fix or delete the file and reopen the design.

When saving to a new folder, `save_design` rewrites prop-library paths so placed props stay linked.

Interior companion tools (see [Rooms and crew](#rooms-and-crew) for room operations):

- `check_crew_route` traces crew pathfinding between two rooms, parts, points, or along a saved probe name. You can simulate a locked door or a lift positioned at a specific stop to diagnose failures.
- `list_station_sets`, `list_routes`, and `list_crew_spots` inspect station sets, saved probes, and crew positions. `list_station_sets` and `list_crew_spots` return up to 20 entries per call; paginate with `offset`.
- `set_station_set`, `save_route`, `delete_route`, and `delete_broken_records` update companion data as single undo steps.

A guided workflow—from references and scale through in-game testing—is exposed as the `drydock://guide` resource (a brief index) and the `start-guided-session` prompt. Call `get_guide` with a step ID to load that step in full on demand. Surface-texturing steps follow one cohesive procedure; see [Texturing](texturing.md). Claude executes steps in order, shows its progress, and never overwrites files without approval.

## Edit points, edges, and faces

A **face** matches what you click in the app: one triangle or quad, or several merged coplanar faces. Its ID is the lowest stored triangle or quad index within it.

`list_faces` lists a part's faces (largest first by default; nearest to a point with `near`; filtered by normal with `facing`). It returns 20 faces per call with pagination instructions; pass `numbers` to include vertex indices.

Face numbers passed to edit, texture, and UV tools operate on the full merged face, with two exceptions:

- `set_face_attributes` paints a full merged face, but if two unjoined triangles merely look like a quad, it paints only the indexed triangle.
- Inside scripts—and inside `apply_edits` after a geometry-changing edit—texture and UV edits address only the exact stored faces you pass.

`join_faces` merges adjacent coplanar faces into one face; `join_flat_faces` does this across all flat regions of a part (neither alters triangles).

Element-level edit tools:

- `move_elements` transforms points, edges, or faces. Pass `uv: 'correct'` to slide geometry across stationary textures, and `falloff` for soft-selection distance falloff. See [Hull shape](guide/hull-shape.md).
- `slide_elements` slides vertices along connected edges or edges along adjacent faces. See [Hull shape](guide/hull-shape.md).
- `knife_cut` slices lines into faces visible from a viewpoint or direction. See [Hull shape](guide/hull-shape.md).
- `merge_points` merges vertices to their centroid, first or last vertex, or per-component centroid.
- `merge_by_distance` welds vertices closer than a specified threshold.
- `dissolve` removes points, edges, or faces while merging surrounding faces without changing the silhouette.
- `delete_elements` removes faces touching the specified points, edges, or faces. Box selections only remove faces fully enclosed in the box, which can leave an open shell (reported with coordinates). To remove an entire connected shell, pass one seed face: `{ "seed": 6, "maxAngleDeg": 180 }`.
- `cut_part` performs Boolean cuts. If another part passes completely through the new cavity and fills at least 30% of it (such as an armor belt crossing a hangar cutout), the reply warns which part and percentage; `check` also reports this for every recorded cut. Turrets in wells, landing gear in bays, and doors in frames are excluded from these warnings.
- `check` and `find_shape_faults` report open hull parts and hole locations (listing coordinates for the first few when many are open). Pass `part` to `find_shape_faults` to list all open edges of one part. Join-fault checks skip open parts. Opening a part triggers an immediate warning and repeats once on a later edit nearby.
- `shade_faces` toggles smooth/flat shading on faces; `mark_edges` marks edges sharp or smooth. Both update normals only, survive subsequent edits, and report how many edges could not hold a mark and why. See [Curves and edges](guide/curves-and-edges.md).

When live symmetry is enabled on a part, edits apply symmetry automatically and note it in the reply. `keep_symmetric` toggles live symmetry (matching the app header switch). If the two halves differ, Drydock refuses unless you ask it to symmetrize from the kept half in the same undo step.

Whole-part tools:

- `add_part_of_type` places primitives using the same builders as the **Add** menu; `add_shape` creates boxes, wedges, cylinders, cones, spheres, capsules, or tori, and `set_primitive` rebuilds an added primitive in place with its frame, cuts, and steps. `place_kit` inserts kit pieces, `import_mesh` imports meshes (`offset` translates them), and `copy_parts_to_point` duplicates parts within the design.
- **Lofts, hull wrapping, canopy windows, and curve shapes:** `add_loft_by_corners` creates editable drawn-section lofts, `edit_loft` updates sections in place, `convert_to_loft` converts a primitive (not torus) or one-loop Mesh/Body into a loft, `remake_from_sections` rebuilds from sections or curves, `set_follows_loft` links parts to follow a loft, and `wrap_rooms_in_hull` wraps rooms in a closed, editable Form Hull. `set_line_default`, `set_shape_points`, `set_shape_lines`, and `set_shape_areas` edit parametric curve points, lines, and surface areas. `conform_to_surface` projects a part or faces onto a target surface. `make_canopy_window` turns a Hull or Mesh part into a 3D Window (optionally cutting the hull), and `set_canopy_window` edits its cutting, glass opacity, or room.
- **Cuts, part types, and symmetry:** `list_cuts` lists recorded cuts, slices, and plates on a part by step, and `change_or_remove_cut` changes or removes a cut's cutter and rebuilds. `change_part_type` converts a part to another spacecraft-legal type in place, and `extract_face_to_part` extracts selected faces into a new part (or converts in place). `keep_on_both_sides` maintains a linked mirrored copy of a Hull or Mesh part across the centerline.
- `join_parts` and `separate_parts` merge and split parts; `extrude_edges` extrudes edges.
- `hide_elements` hides and shows faces (equivalent to `H` in edit mode).

The 3D cursor, pivot, orientation, and clipboard belong strictly to the user; MCP tools do not touch them.

In the app, `get_selection` returns active edit-mode selections formatted for edit tools. Selections larger than 100 faces, 40 edges, or 100 points return counts only unless you pass `full: true`.

For undo history and reference inspection: `undo` and `redo` step backward and forward (one tool call is one step; in the app this may include user steps), `history` reports the next undo/redo labels and save state, `list_part_types` and `describe_part_type` inspect the part-type catalog, `measure_surface` casts rays for surface hits/normals/face IDs, `memory_breakdown` reports memory usage against the game's 120,000,000-byte limit, `fix_problem` applies a check finding's repair, and `check_rooms_in_hull` evaluates how rooms sit inside the hull.

## Textures and layers

Textures support non-destructive layer stacks. The game receives only the flattened sheet; see [Painted textures](guide/painted-textures.md) and the full workflow in [Texturing](texturing.md). Each tool is one undo step:

- `start_texture_layers` converts a texture into a layer stack with its current image on the bottom and an empty paint layer above. Game library textures are copied into the design as custom images (noting any size change).
- `add_layer` adds a `paint` (empty), `fill` (solid or gradient), `image`, `text`, or `screen` (display) layer. Text and displays store editable parameters (fonts: `sans`, `lcars`, or a font file). For image layers, pass the PNG path in `image` beside `layer` (not nested inside it). Use `like` to duplicate another layer in the same texture, `at` for bottom-up stack index (`0` = bottom), and `mask` to restrict visibility.
- `set_layer` updates name, visibility, opacity (`0`–`1`), blend mode, fill, text, display, or mask (for text/displays, send only changed fields). Masks accept:
  - `{ faces }` — restrict to listed faces.
  - `{ rules, noise, faces }` — procedural masks computed in feet from ship geometry. Rules take `kind` (`outer-edge`, `inner-corner`, `height`, `facing`, or `faces`) and `how` (`both`, `either`, or `not`). `noise` roughens mask edges (for example, `{ "rules": [{ "kind": "outer-edge", "within": 0.3 }], "noise": { "size": 0.5 } }`). Replies report face coverage. Masks do not bake shading or lighting; see [Painted textures](guide/painted-textures.md).
  - `null` — show across the full layer.
- `set_layer_image` replaces pixels on a `paint` or `image` layer from a PNG file.
- `draw_picture` generates a procedural image from ordered steps and outputs it to a new layer, an existing layer, faces, or preview only.
- `move_layer` reorders a layer from the bottom.
- `remove_layer` deletes a layer (the last remaining layer cannot be removed).
- `resize_texture_layers` resizes all layers in a texture to any dimensions between `1` and `2048` px per side.
- `commit_texture` flattens one texture's layers onto its game sheet; `depth` and `dither` persist sheet quantization settings (`depth` `32` preserves full color).
- `commit_all_textures` flattens all out-of-date sheets (matching **Commit**).

`add_layer` and `set_layer_image` reject PNGs whose dimensions differ from the layer stack. Set `fit` to `resample` (stretch to fit) or `middle` (center unscaled). Images wider or taller than 2048 px are scaled down to fit first, even with `middle`. Neither tool modifies the source PNG.

**Procedural pictures.** `draw_picture` renders seamless or non-seamless images from `1` to `2048` px per side without external files. Pass an ordered list of bottom-to-top steps; each produces a `0`–`1` grayscale mask blended as a color or color ramp:

| Step | Effect |
|---|---|
| `fill` | Uniform value |
| `gradient` | Linear or radial transition |
| `noise` | Soft clouds, thin ridges, patches, or cell borders (elongated sizes create streaks) |
| `lines` | Evenly spaced lines at any angle |
| `threads` | Interwoven warp/weft threads |
| `shape` | Single, repeated, or gridded box, ellipse, polygon, or path |
| `scatter` | Randomized copies of a shape with varied size, angle, and gray value |
| `blur`, `levels`, `warp` | Post-processing on an earlier step or full image (softening, contrast, distortion) |

Steps support blend modes, opacity, and optional names so later steps can mask against them.

- Output tiles seamlessly unless `repeats` is `false`. Drydock may adjust spacing slightly to tile cleanly (warning if adjusted by more than 2%).
- Lengths default to pixels; pass `px_per_ft` to specify inches scaled accurately to ship geometry.
- Output is deterministic for identical inputs.
- Target a new layer (`texture`), an existing layer (`texture` + `layer`), a new texture on faces (`faces`), or preview only (omit targets to leave the design unchanged).
- Overly expensive step lists are rejected with guidance on what to reduce. In the app, large generations run on a background thread so you stay productive.
- Never bake shading or highlights—in-game lighting handles them.

Layer edits do not update the sheet until commit or save, though `render_view` previews current layers without altering the design.

**External image editors.** `render_u_v` accepts `texture` instead of `faces` to render the full texture's UV layout at native resolution with a transparent background (set `picture: true` to include the image underneath). Pass `save_png` to write a new PNG file (refuses to overwrite existing files; also works with `faces`).

**Saving layers.** `save_design` flattens out-of-date sheets first (not an undo step), then exports layers as PNGs into the `textures` folder. Replies report:

- Colors shifted due to palette quantization
- Textures keeping their previous sheet and why
- Layers saved under new filenames when overwriting the old path is unsafe
- Layers that failed to write (leaving unsaved changes)

The desktop app automatically reloads externally modified layer PNGs (see [Painted textures](guide/painted-textures.md)). The standalone server does not watch files—call `set_layer_image` after editing a PNG externally.

**Image aspect ratios.** `apply_texture` treats `size` as the width of one repeat and derives height from the image's aspect ratio (only `facing` projection forces square repeats, matching the game). To apply pre-authored UVs, use projection `keep`. Generated textures from `paint_atlas_sheet` accept separate `sizePx` and `heightPx` dimensions starting at `1` px.

## Sheets, marks and panel lines

See [Trim sheets, lettering, displays and lines](texturing.md#6-trim-sheets-lettering-displays-and-lines) for the workflow. Each mutation is one undo step.

| Tool | Purpose |
|---|---|
| `list_sheets_and_marks` | Lists layered textures, trim sheets, marks, panel lines, named design colors, and custom screen styles (pass `texture` or `part` for full details). Long lists cap at 40 items per category and report remaining counts. Read-only. |
| `set_trim_sheet` | Creates a trim sheet or edits its strips. |
| `mark_strips` | Defines trim-sheet strips on an existing image. Without `strips`, proposes strips without modifying the design. |
| `map_to_strip`, `snap_u_vs_to_strip` | Maps faces or UV islands onto strips. Without `strip`, `map_to_strip` chooses the best-fitting strip per face run. |
| `copy_to_other_side` | Mirrors a part across the ship while keeping text and images unmirrored. |
| `add_screen`, `set_screen_style` | Places displays on faces and defines custom display styles. |
| `design_colors` | Lists or edits named colors. With `repaint: true`, updates everything using that color. |
| `render_texture` | Renders a texture flat from its layers (or `game: true` for the game sheet). Caps preview output at 1024 px while reporting true dimensions (`size` overrides up to 2048 px). |
| `add_lettering`, `set_lettering` | Places editable lettering or graphics on flat hull faces. |
| `place_decal`, `copy_to_decal` | Applies an image decal to faces or copies a hull region onto a decal. |
| `make_ship_light` | Converts parts into lamps controlled by the ship's light switch. |
| `add_panel_lines`, `edit_panel_lines` | Draws, moves, or deletes panel lines. |

- **Editing strips.** Provide all strips top-to-bottom, sending only changed fields per strip. Omitted strips are removed; if faces reference a removed strip, pass `into` to reassign them.
- **Trim sheets from existing images.** Drydock records strip bounds on the texture without altering its image. Moving a strip edge leaves existing faces untouched unless `refit: true` is set.
- **Strip sizing.** `lay: "proportions"` keeps uniform aspect scale (no stretching); `fit` stretches across face height (best for solid colors and stripes); `true` uses exact texel scale (taller faces clip only with user confirmation).
- **Fonts.** Supply a `.ttf` or `.otf` path (up to 8 MB). On save, Drydock copies it into the design's `textures` folder without overwriting existing files.
- **Dry runs.** `add_lettering` and `add_panel_lines` accept `dry_run: true` to report fit, max fitting height, eligible faces, or line lengths/errors without modifying the design.
- **Display styles.** No default exists—derive style from user references or ask first.
- **Approval.** Ask before globally repainting a named color, recoloring other lenses, or regenerating manually cut panel lines.
- **Palette room.** Tools needing a free slot accept `make_room`.

In `apply_edits` and scripts, these edits take different field names—query `tool_help` with `apply_edits` or `run_script` for details. In scripts, `api.markSpot`, `api.flatAreas`, `api.previewPanelLines`, `api.renderTexture`, and `api.uvIslands` accept companion data as their second argument (pass `null` to read the design's current companion).

## Slots, finish, and UVs

- `add_texture` and `preview_texture_import` import images with `depth` and `dither`. `apply_texture` accepts those same options for new images and reports when images shrink to the 2048 px limit.
- `pack_palette`, `palette_report`, `replace_texture_image`, `move_palette_slot`, `merge_palette_slots`, `free_palette_slot`, and `pin_palette_slot` manage palette slots.
- `paint_faces`, `set_corner_glow`, `set_effect_intensity`, and `set_system_effect` handle Finish properties.
- `uv_islands` and `render_u_v` inspect UVs. `unwrap`, `project_u_v`, `strip_u_v`, `pack_islands`, and `atlas_textures` generate layouts.
- `mark_seams`, `seams_from_angle`, `clear_pending_seams`, and `pin_u_vs` control subsequent unwraps.
- `transform_u_v`, `stitch_u_vs`, `weld_u_vs`, `align_u_vs`, `flip_u_vs`, and `snap_u_vs_to_texel` edit UV placement. In `pack_islands`, `overlaps: 'separate'` corresponds to **Separate overlapping islands**.
- `set_texel_detail`, `set_own_texels`, and `set_follows_hull` control per-face and overlay flags.

## Reference pictures

- `list_references` summarizes each reference plane.
- `read_reference` displays one reference image.
- `add_or_change_reference` adds a PNG or JPEG plane on the front, back, left, right, top, or bottom view (saving a PNG copy inside the design's `references` folder), or moves, resizes, locks, or hides an existing plane.
- `measure_reference` measures drawings and photos by pixel: zoomed crops with rulers, edge detection along a line, or multi-station silhouettes (in feet when calibrated). Read-only.

Users can add references via **Add picture…** or **Add from link…**. Claude can call `add_reference_from_url` (desktop app only—the standalone server directs Claude to use the app); user approval uses the same dialog as manual links. Files inside `references` are readable.

`add_reference_from_url` blocks local-network hosts prior to making a request:

- `localhost` and single-label hostnames without dots
- Names ending in `.localhost`, `.local`, `.lan`, `.internal`, or `.home.arpa`
- Loopback, private, link-local, CGNAT (`100.64.0.0/10`), unspecified (`0.0.0.0/8`, `::`), benchmarking (`198.18.0.0/15`), multicast, and reserved/broadcast (`240.0.0.0/4`) IPv4 addresses; IPv6 ULA (`fc00::/7`), link-local (`fe80::/10`), multicast (`ff00::/8`), and IPv4-mapped IPv6 addresses (including hostnames resolving to any of them)
- Hostnames that fail DNS resolution

This filter raises the bar against accidental local access, though it is not a hard guarantee. Manual **Add from link…** accepts any `https` host.

## Linked copies and sketches

- `duplicate_linked` creates a linked copy (equivalent to `Alt+D`).
- `unlink_part` detaches a linked copy from its group.
- `list_sketches` lists sketches.
- `set_sketch` draws, erases, hides, or locks a sketch (returning its ID at the end).
- `remove_sketch` deletes a sketch.

## Doors

- `make_door` mirrors **Make Door** and **Edit Motion** (see [Doors and windows](guide/doors-and-windows.md)). Pass a door ID to rebuild it. `motion`, `preset`, `access`, `sides`, `helpers`, and `states` are optional:
  - `helpers: false` omits the doorway void, hull void, and walk path.
  - `states: false` keeps existing states untouched; `states: true` regenerates states `1`–`10` from motion. When omitted, Drydock regenerates states unless the door preserves custom states (in which case provide `motion` or `states: true`). Passing `motion` with `states: false` is refused.
- `add_door_to_raw_rooms` cuts the wall and inserts a `38 × 80 in` door (or `40 × 80 in` exterior). Minimum size is `38 in` wide by `2 m` high.
- `set_door_or_gear_state` sets a door state (`0` = Closed, `10` = Open), useful before calling `render_view`.

## Turrets

In the game, turrets are a single part containing an exterior gun and an interior gunner station.

- `make_turret` merges Mesh and Hull parts into a turret, proposing pivots, axes, and muzzle (auto-selecting the gun when omitted). Pass `dry_run: true` to preview without changing the design. Converting Hull parts removes them from hull volume.
- `set_turret` with only `id` inspects pieces, pivots, firing range, gunner placement, and gun direction. Pass `points` to move pivots/muzzle, `gunner` (with floor point `gunner.on`) to position the gunner and screen facing the seat direction, or `drop_frames: true` to strip unused firing/reloading frames (the game does not render them on ships).
- `edit_turret_piece` with `action: 'out'` extracts the base or gun as a Mesh part for editing; `action: 'in'` puts Mesh and Hull parts back while keeping pivots and muzzle. Adding the first gun to a gunless turret instead proposes gun pivot, muzzle, and aim direction from its geometry and clears any custom gunner camera.
- `check_turret_arcs` reports firing clearance against the ship (`clear` vs blocked percentage, up to 12 blocked arcs, and obstructing parts). Choose `state`: `flight` (gear up, doors shut), `landed` (gear down, doors open), or `stored`. Grid resolution is `6°` (`2°` with `fine: true`; falls back to `6°` with a notice if the design changes during computation). Read-only.
- To move only the exterior gun assembly, run `move_turret_piece` for base and gun inside a single `apply_edits`. `transform_parts` moves the entire turret including gunner position and screen, leaving seat and console behind.
- `find_hinge_line` can also compute a base or gun hinge line along selected edges.

All angles are in degrees: turn `0` matches the modeled pose (positive turns left of the gunner), and positive tilt tilts toward the base axis.

Players can aim freely in all directions; crew only fire on the hemisphere facing the base axis. Only energy turrets can strike their own ship, and Mesh parts do not block shots.

## Turrets and props

- `move_turret_piece` transforms one piece of a turret—`'base'`, `'gun'`, `'screen'` (gunner screen), or `'gunner'` (gunner position)—given turret ID, piece name, and a matrix (as in `transform_parts`). Other pieces stay fixed. Moving `'screen'` or `'gunner'` also moves turret-set parts on that side. `'screen'` is rejected on turrets without a gunner screen. Each call is one undo step; see [Turret pieces](library.md#functions-for-the-app).
- `list_station_sets` includes turret sets (parts near each turret's gunner screen and gunner position).
- `define_prop` and `place_prop` support stations, consoles, fittings (service panels, status displays, berths, posts, game tables, item spots, lights, and name plates), and turrets. `define_prop` rejects unsupported part types with explanations. `place_prop` warns when a placed part needs follow-up setup (an untied panel, a 0 m³ weapon bay or FTL drive, or an inactive duplicate shield/sensor station).
- `place_prop` detects the target room at the prop's center (or both side rooms for doors); unmatched sides keep the library's group names with a warning. Matches app behavior.
- Palette-full refusals list freeing options and their costs. Ask the user before retrying with `make_room`.
- `list_props` lists library props and placed props with their link status, reporting what each override changed (shape, paint, module, crew spot, or a combination).
- `place_prop` inserts a linked or appended prop at a point or transform matrix, using `room_group` for its room and `back_group` for the opposite side of a door. `duplicate_placed_props` duplicates placed props as linked copies.
- `define_prop` creates, edits, and dissolves props in a library design. `set_prop_foot` sets where a prop stands on the surface beneath it.
- `reload_library` refreshes linked props; `relocate_library` updates a library's path; `make_prop_local` unlinks a placed prop.
- `revert_prop_overrides` restores library defaults on overridden placed props.

## Landing gear

Landing gear supports nested hinges and sliding pieces (see [Landing gear](guide/landing-gear.md)).

- `preview_gear` previews what `make_gear` will produce from a set of parts: hull volume before/after, unmoved parts, and bounding size.
- `find_hinge_line` computes a hinge axis from an edge, two vertices, or edges around a cylindrical end.
- `make_gear` converts Mesh and Hull parts into a gear assembly; `set_gear_motion` updates hinges and slides.
- `gear_info` reports pieces, motions, landed/flight bounding boxes, and ownership of each stored state.
- `take_gear_apart` extracts pieces (or one step) as Mesh parts; `put_back_gear` reassembles them and can include additional parts.
- `set_gear_step` regenerates a step or clears its faces; `mirror_gear` mirrors to the opposite side.

`check` also surfaces issues detected from landing-gear metadata.

## Shorthand single-option tools

To stay discoverable when clients only inspect tool names, several options also have dedicated shorthand tools (originals remain available):

| Tool | Description | Equivalent |
|---|---|---|
| `see_section` | Renders a cross-section slice with gaps, depths, and heights in feet. | `render_view` with `section` |
| `see_join` | Renders both sides of a two-part join and diagnoses faults. | `render_view` with `join` |
| `see_before_after` | Renders before-and-after views around the last change. | `render_view` with `before_after` |
| `see_loft_sections` | Draws loft profiles with numbered vertices without creating geometry. | `add_section_loft` with `preview` |
| `see_beside_reference` | Draws a reference image beside the ship at matching scale. | `read_reference` with `beside` |
| `measure_between_parts` | Measures gap or interpenetration depth between two parts. | `measure` with `apart` |
| `unite_parts` | Unions two parts into one shell. | `cut_part` with mode `union` |
| `replace_loft` | Rebuilds a loft from new sections while keeping the part. | `add_section_loft` with `replace` |

## Other tool fields

- `measure` accepts `corner` to return the corner angle.
- `list_parts` filters by palette slot (`material`) or slots used by another part (`like_part`).
- `compare_with_reference` with `from_planes: true` scores the design against visible reference planes using each plane's scale.
- `render_view` with `references: true` displays visible reference planes (listing their names in the reply).
- `render_view` with `models: true` renders game-spawned interior furniture (a table and four chairs at each game table; a seat and screen at legacy consoles; a seat only at command consoles) that the game designer hides.
- `render_view` with `as_user: true` and `view: 'window'` matches the active tab's display mode, **As in Game**, and ship state.
- `render_view` with `ship_state` renders in-flight states: `rest`, `flight`, `warp`, `wormhole+`, `wormhole-`, `wormhole0`, `damaged`, or `shields`, switching surface effects, engine glow, and shield bubble (dark background so lights read clearly). Because the shield bubble spans twice the ship's size, position `camera` far back to frame it.
- `render_view` with `damage` (`0`–`1`) displays hull damage on faces with the hull surface effect (defaults `ship_state` to `damaged`).
- `render_view` with `alert` (`green`, `yellow`, or `red`) sets screen alert state (taking the higher of `alert` and damage-driven alert).
- `render_view` with `save` writes a PNG to disk; pass `show: false` to save without attaching the image to Claude's response (saving tokens during batch captures). `see_section`, `see_join`, and `see_before_after` support the same fields (see [Files](#files)).
- `see_join` with `height_ft` (`1`–`5000`) sets vertical framing for wider views (`render_view` accepts `height_ft` inside `join`).
- `render_view` with `display` (`solid`, `wireframe`, or `face_orientation`) chooses the display mode (no X-Ray, since renders already show all parts). With `as_user: true`, hidden parts and parts outside local view are omitted.
- `render_view` accepts a height cut in feet (incompatible with `cutaway`; refused with `view: 'window'` + `as_user` when the tab already has a cut).
- `render_view` with `look` chooses lighting: `'preview'` (the default designer Preview), `'edit'` (matches the editing viewport; `icon_parts` picks `'drydock'` or `'game'` icons), `'flight'` (in-flight visuals), or `'form'` (one gray with camera-following light and dark bend lines for judging shape).
- `render_view` accepts a landing gear state option (`'stored'` by default, honoring each part's state from `set_door_or_gear_state`, plus `'extended'` or `'retracted'`).
- `render_view` with `sketches: true` draws visible sketches as lines over the design (`list_sketches` lists them).
- `render_view` with `effects` and `effect_time` controls surface-effect state and game-clock animation time.

`models`, `ship_state`, `damage`, and `alert` have no effect when `look` is `'edit'` or `'form'` (noted in the reply). Heavy-damage smoke is not rendered.

## Things and groups

MCP tools share the viewport's assembly model (see [Symmetry and copies](guide/symmetry-and-copies.md)):

- `list_assemblies` lists custom groups, hulls with panel lines, and stations, consoles, and turrets with their sets. Game-owned parts are counted and listed with `game: true`.
- `list_parts`, `get_part`, and `get_selection` report what each part belongs to and its group.
- `delete_part` and `copy_parts_to_point` include attached belongings (listing affected parts); pass `alone: true` to target only the named parts.
- `name_part` renames a part; `hide_or_lock_parts` sets game visibility and lock flags; `set_part_group` sets or clears a part's game group name.
- `group_parts`, `set_group`, and `ungroup` manage custom groups.

`transform_parts` transforms the parts you pass. Panel lines automatically follow their hull; to move a station together with its set, pass all IDs in the set.

## Rooms and crew

These tools back the [Interior](guide/rooms.md) tab. Every mutation is one undo step, and dimensions are in feet. Call `tool_help` on any tool for full input constraints.

**Naming:**

- **Room:** by name. When multiple rooms share a name, use `#81` (the room containing part 81); refusals display those IDs.
- **Joint** (door, opening, window, lift, stairs, or entrance): by key (such as `link-4`) or paired rooms (such as `Galley - Hall`). `list_rooms` with a room returns joint keys, positions, sizes, and lift stops formatted for `set_lift`.

| Category | Tools |
|---|---|
| Inspect | `list_rooms` (problem rooms first; pass a room for full geometry, joints, sides, uses, cost, and issues) and `preview_room` (inspects an interior space and previews the room it would create). |
| Create & edit | `add_room`, `add_room_from_hull` (entire inside of a hull part), `set_room_shape` (new outline, height, or scale), `resize_room` (moves one side), `set_room` (name, walls, light, gravity, crew use, storage, note, inner walls of a hull room), `move_rooms`, `split_room`, `merge_rooms`, `group_rooms` (keeps rooms together as one named group across reshapes), `delete_room`. |
| Ownership & inner walls | `detach_room_part` (marks a managed child part Custom while keeping its room lighting group), `set_part_room` (reassigns eligible parts to a room or exterior), `sync_room_groups` (aligns every part in a room to one game group, preserving mod tags), `regenerate_inner_walls` (copies a room's inner wall mesh from its linked or enclosing closed Hull part). |
| Platforms & edges | `add_platform` (floor with independent gravity by size, corners, or full floor), `set_room` with `gravity_height`, `set_room_edges` (barrier edges vs open edges). |
| Reshape | `pull_room_wall` (pulls a wall, edge, floor, opening rim, or hallway end like the mouse), `convert_room_to_shape` (converts room geometry for hull tools). |
| Duplicate | `duplicate_rooms`, `array_rooms` (row, along a wall, or ring). Copies stay linked until `duplicate_rooms` is called with `unlink: true`. |
| Walkable space | `fit_walked_space` (fits walkable voids to a modeled room with fit score). |
| Repair | `fix_room` (applies the single fix for a room issue; `list_rooms` names it). |
| External rooms | `take_over_room`. |
| Joints | `join_rooms` (door, opening, window, or corridor), `add_corridor` (along a path), `set_room_joint` (move, resize, toggle door), `delete_room_joint`, `rejoin_rooms`. |
| Elevation changes | `add_steps` (stairs, ladder, or ramp), `add_lift`, `set_lift`. |
| Entrances & bays | `add_entrance` (marks or builds an entrance), `try_ship_in_room` (tests whether a ship, box, or vehicle fits). |
| Crew | `add_station_or_berth` (station, screen, seat, berth, post, launcher, runway, or parking spot), `attach_to_object`, `set_collision` (collision style), `generate_walk_paths`, `check_crew_route`, `set_firing_point` (bay firing origin). |

**Platforms.** Every platform is treated as a room by room tools and appears nested beneath its parent room in `list_rooms`. Its edges remain open until held. Open-to-space rims are not edges—use `set_room_joint` with `hold: true` to keep walkers from stepping over them.

**Rotated rooms.** `list_rooms` displays corners in the room's local axes. For rotated rooms, the first line reports rotation angle, facing direction, and ship-space axis vectors.

**Response size.** Mutation replies summarize changes by name, new part IDs, notes, detached or rejoined joints, and added/cleared findings, capped around 1,500 characters even on 400-room ships (noting omitted lines and how to fetch them). Pass `all: true` to `list_rooms` for full output.

**Pulls.** `pull_room_wall` targets an element by key (such as `p1.2` for a wall, listed by `list_rooms`) or by a point on it. Replies explain how Drydock interpreted the pull and any alternate interpretations so you can undo and resend with `as`.

**Doors.** No tool adds a door unless explicitly requested; corridors open directly into connected rooms.

**Exterior openings.** In `join_rooms` and `set_room_joint`, `outer` defines the hull opening or window shape. Reshaping the hull regenerates the cutout and shaft automatically.

**Open bays.** `join_rooms` with `to: "outside"` and `by: "opening"` opens a room wall, floor, or ceiling to space (`shape` defines the outline; `hold: true` guards the rim).

**Dry runs.** `move_rooms`, `pull_room_wall`, and `fit_walked_space` accept `try: true` to preview outcomes without editing. `try_ship_in_room` is always read-only.

**Required settings.** `add_room` requires explicit `walls` (`plain` or `none`) and `light`—ask the user if unspecified. Set `own_pictures: false` to reuse wall textures for floor and ceiling without spending extra palette slots (also works in `add_corridor` and `set_room`). Set `flat_color: true` for untextured solid colors. Plain ceilings on new rooms emit light automatically because room lights do not reach ceilings; toggle this on new or existing rooms via `set_room` with `ceiling_glow`. Specify shape using exactly one of: size, outline + height, existing parts, or an interior point.

**Rooms from existing spaces.** Call `preview_room` at a point ~3 ft above a floor to inspect space bounds, surrounding hull, and leaks. Call `add_room` with `inside` and the same point to create the room. Inside a closed hull, inner hull faces form the walls (pass `line: true` to clone those faces onto the room); `walls` must be `none`.

### Crew walk

`walk_crew` simulates crew movement as in [Preview](guide/preview.md) with one person at each berth, without modifying the design. Pass simulated time in seconds (`30`–`600`; default `180`). Simulation stops early when everyone reaches a station or stalls, after `30 s` of wall time, or when the design changes—reporting how far it progressed. You can keep editing and saving while it runs.

Replies report how many officers, crew, and troops reached stations, what passengers did, and each unique obstacle once (with affected people, part, and location) rather than a step-by-step log.

Simulation conditions are fixed: ship landed on the ground, power off, default human bodies, and player aboard as commander.

### Room contents

- `place_on` sets items on a floor, wall, ceiling, or other object.
- `arrange_in_room` arrays copies in a row or ring, mirrors across a room, aligns, or distributes items as one undo step.
- `room_cost` reports each room's share of the game memory limit, largest first.
- `save_room_to_library` saves rooms into the open prop library. To save rooms from a ship, save the ship, open the library, pass the ship path as `from`, and call `save_design`. No tool creates a prop library—create one once per project via **File › Prop Library › Open Prop Library**.
- `place_saved_room` inserts a saved room into a ship (pass `mirror: true` to mirror it). `list_props` lists both props and saved rooms.

Claude reads the room's note and user instructions before furnishing and prefers existing props rather than filling a room solely from its name.

### Room light

- `bake_room_light` bakes lamp and panel illumination into room corner glow (target rooms by name or parts).
- `clear_baked_light` removes baked glow.
- `fix_dim_room` lists sources keeping a Dim room bright—glowing windows and seats in bright areas (excluding transporter operators, who only serve people in the same room area). It makes no changes until you pass the keys to add or remove.

See [Light and gravity](guide/light-and-gravity.md).

## Rooms made outside Drydock

`list_rooms` labels rooms built outside Drydock as **found**. They remain readable, but mutating tools refuse them with:

> Galley was made outside Drydock, and Drydock doesn't keep track of it yet. Ask the user whether it may: its parts stay as they are. With a yes, call take_over_room, then this again.

- Ask the user first. On approval, `take_over_room` begins tracking the room without altering its parts (pass `all: true` to take over all found rooms).
- `try_ship_in_room`, `fit_walked_space` with `try: true`, and `check_crew_route` also work on found rooms.
- `generate_walk_paths` skips found rooms (listing them) and refuses if every room is found.

After `take_over_room`, Drydock does not regenerate the room's parts automatically:

- `resize_room`, `split_room`, and `merge_rooms` require a readable outline from the walkable space; otherwise use a scale in `set_room_shape` or edit the mesh directly.
- `resize_room`, `set_room_shape` (outline or height), and `add_corridor` (on an existing corridor) leave walkable space untouched and note it. Pass `replace_walked: true` to regenerate walkable space to fit—always ask the user first, regardless of **Preferences › Rooms**. `fix_room` can then regenerate walkable space or resize the room to match it.
- `split_room` splits the walkable space while keeping the wall geometry intact.
- `delete_room` requires explicit `parts`: `true` removes the room's parts, while `false` only stops tracking the room and leaves its parts behind. Pass `contents: true` to also delete items inside. Ask the user which option they want.

Rooms derived from a hull's interior cannot be moved—move the hull instead.

### Room tool refusals

Refusals explain the reason and end with `"Nothing was changed."` Misspelled names suggest the closest matches. If the companion block could not be read on open, all room and joint edits are refused because they cannot be saved—open the design in the Drydock version that wrote it, or fix/remove the legacy `.drydock.json` file.

## Systems, Finalize and the game library

These tools manage volumes, modules, and ship reports matching the [Systems](guide/volumes-and-modules.md) tab:

- `systems_report` returns the game's ship report at the design's chosen quality (or a temporary override quality), plus **Min Quality** (used by Finalize) and any checks that fail at Min Quality despite passing at chosen quality. Read-only.
- `set_parts_quality` sets chosen quality (`1`–`255`) in the companion block without changing Min Quality (use `set_design_properties` for Min Quality).
- `set_volumes` assigns one or more volumes in order using the game dialog's rules: exceeding hull volume pulls first from framework and then proportionally from other systems; spare volume returns to framework. Replies report what shifted. Pass `rebalance: false` to store exact values (refusing sums over hull volume). Refused when hull volume is unmeasured.
- `fit_volumes` fits volumes to current measured hull volume using the same rules.
- `list_modules` lists modules for one of the six design slots (`cnc`, `hull`, `lifeSupport`, `maneuverDrive`, `powerPlant`, `capacitor`) or station/turret system categories (`shield`, `ftl`, `weapon`, `weaponBay`, `turret`, `transporter`, `sensor`, `medic`) via `slot`, or for a single station, console, or turret via `part`—along with report lines that change per module. Catalog queries by `slot` work even without an open design. Read-only.
- `swap_module` replaces a module in one of the six design slots (or a single station, console, or turret via `part`) by name or ID, returning changed report lines and added/cleared findings (`dry_run: true` previews). Swapping a second shield or sensor station notes that the first station still governs the ship.
  - With `part`, only the module changes (shape, placement, effect, operator, and ties remain intact). One call updates one part; to swap two parts in one undo step (like the app's **Module** row), send one `setPartModule(id, cid)` edit per part to `apply_edits`.
  - Refuses parts with no selectable module (helm, navigator, command, power relay), legacy turrets, and incompatible modules (listing valid alternatives). Every refusal ends with `"Nothing was changed."`
  - New FTL drives start at `0 m³` with a warning; assign volume using `set_volumes`.
- `set_station_pads` sets transporter pad count or individual pad floor coordinates.
- `list_crew_roles` reports crew readiness: autopilot capability, officer readiness, per-station/console/turret rows, crewed bays, transporter requirements, berths, life support, and doors. Names the station required for any missing flight role. Evaluates at chosen quality and runs checks for unreachable stations (reached via nearby berth, clear line of sight from a berth, or walk paths). Read-only. See [Stations and crew](guide/stations-and-crew.md).
- `hull_volume` returns game hull volume and identifies which of the three estimates governs it.

Each mutation is one undo step.

**Finalize.** `suggest_hull_volume` previews how Finalize can increase hull volume without altering the design, reporting the best offset (< 1 m per axis) and volume gain. `finalize_design` builds and writes `Name.final.SoH` next to the design without modifying the design itself (see [Finalize](guide/finalize.md)).

`finalize_design` refuses and writes nothing when:

- The design is unsaved or has unsaved changes (save first).
- The design is already a final copy.
- Any Finalize-blocking check fails on the design or copy (replies list the findings and step). Volumes exceeding hull volume block Finalize—run `fit_volumes` or `set_volumes` first.
- The call passes `accept`. Finalize never adds interior filler boxes because they do not work in game.

In the desktop app, `finalize_design` opens Finalize in the Launch column and prompts the user as needed (saving first, overwriting externally changed final copies, or saving near the game size limit). On the standalone server, existing `.final.SoH` files not written or changed by this session are preserved unless `replace: true` is passed.

**Game library.** These four tools are available only in the desktop app and are Windows-only via the library hook / `drydock-client` under **Play with Mods** (see [Finalize](guide/finalize.md)):

- `save_to_library` opens Finalize at its library stage (running Finalize first if the design changed since its last final copy). Nothing uploads until the user clicks **Save to library** and confirms inside the game window.
- `list_library` lists designs in the library (one per line), reusing the Library panel's cached list or refreshing once if empty.
- `open_from_library` and `media_save` open the Library panel and prompt the user to click the button and choose a design or media item inside the game window.

Replies report the game's response or indicate whether the user canceled or declined.

## Mods (app only)

These four tools are available only in the desktop app and mirror Drydock's mod authoring UI (enforcing the 127-byte UTF-8 group tag limit and preserving room prefixes verbatim):

- `list_mod_features` lists enabled mods, asset packs, placeable `objects[]`, attachable `behaviors[]`, displays, model rigs, and the 9 canonical `sys:<key>` system markers.
- `place_mod_object` places a mod object (including hidden marker objects and `sys:<key>` system markers) as a single undo step at `[x, y, z]` with optional yaw, size, room prefix, and parameters.
- `set_mod_tags` sets, updates, or clears `#osd*` / `#osm*` tags (`display`, `anim`, `light`, `model`, custom behavior, and system marker) on one or more parts.
- `list_mod_tags` inspects parsed mod tags and byte budgets across parts in the open design.

## Active tab

Claude targets the active tab of the most recently focused Drydock window. An in-flight call finishes on the tab where it started even if you switch tabs; subsequent calls target the newly active tab. Every reply begins with the design name.

- `open_design` opens a new tab (or brings an existing tab—including one holding a recovery copy—to the front and focuses its window).
- `new_design` opens a new blank tab.
- When a window has no tabs, `new_design` and `open_design` create one there. `open_design` rejects files outside that window's project folder. Read-only reference/catalog tools (`get_guide`, `tool_help`, `list_part_types`, `describe_part_type`, and catalog `list_modules` without `part`) still work with no tab open; all other tools report no design is open without jumping to another window.
- Closing a tab mid-call returns a tab-closed error.
- Prompts targeting a background tab (such as Save As or `request_file_access`) bring that tab to the front first. Reference-link approvals leave a notification dot on the tab instead.

## Connect Claude Code to the app

Claude Code can drive the design open in your most recently used Drydock window—seeing your selection, viewport, and sharing your undo history.

The connection starts turned off until you open **Help › Connect AI Assistant…**. Turning it on persists across restarts and opens a dialog showing `"Claude Code can connect to Drydock now."` with next steps.

**AI Assistant pane.** Open **Help › AI Assistant** (or press ``Ctrl+` ``) to run **Claude Code** or **Google Antigravity** directly inside Drydock with zero extra setup (see [AI Assistant pane](claude-pane.md)). The options below are for Claude Desktop or an external terminal.

All connection methods run the same bundled launcher and register the server under the name `drydock`.

**Claude Desktop on Windows.** Install the Drydock extension once:

1. Open **Settings › Extensions › Advanced settings › Install Extension…** (in newer versions, **Settings › Desktop app › Extensions › Manage**).
2. Select `Drydock.mcpb` (click **Show Extension File** to locate it, or drag it directly into Claude's window).
3. Quit Claude completely, including from the system tray.
4. Relaunch Claude to load the extension.

Claude Desktop executes the extension using its bundled Node.js runtime, so it works with both packaged apps and checkout builds. Builds output to `packages/app/dist/mcpb`, and `dist:win` copies `Drydock.mcpb` into `packages/app/release` alongside the Windows installers.

**Linux.** Because there is no official Claude Desktop app on Linux, **Help › Connect AI Assistant…** shows the **Install Antigravity Plugin** / **Update Antigravity Plugin** / **Remove Antigravity Plugin** button alongside a `claude mcp add` command with a **Copy command** button. Run the command once in a terminal for Claude Code.

**Connection test.** Open a ship in Drydock and ask: *"What design is open in Drydock?"* Claude should reply with your ship's name.

**Other ways to connect…** shows the `claude mcp add` command again plus the universal `drydock` MCP JSON entry (with `NODE_OPTIONS` cleared for Antigravity compatibility) and a **Copy MCP JSON** button. Paste it inside the `mcpServers` object of `.mcp.json` or Antigravity's MCP config (or save it as the whole file if none exists). The entry embeds absolute installation paths—re-copy it if you move Drydock.

**Google Antigravity.** Select **Install Antigravity Plugin** (or **Update Antigravity Plugin** / **Remove Antigravity Plugin**) in **Help › Connect AI Assistant…**, or **Install Plugin** / **Update Plugin** / **Remove Plugin** under **Edit › Preferences… › AI Assistant**. This writes a toggleable plugin directory at `~/.gemini/config/plugins/drydock/` (manifest, MCP config, logo, plus `server/` on Linux AppImages) without modifying `~/.gemini/config/config.json`. Packaged builds invoke the launcher through Drydock's own executable with `ELECTRON_RUN_AS_NODE: "1"` and `NODE_OPTIONS: ""`.

Choose the right server for your workflow:

- Use `drydock` while Drydock is open to edit the design inside the app window (311 unique tools, adding `start_drydock`, `get_selection`, the 4 mod authoring tools, and the 4 game library tools).
- Use `drydock-files` (see [Standalone server](#standalone-server)) to work on design files without opening the app (301 unique tools: the file and core tools plus `request_file_access`, omitting `get_selection`, the 4 mod authoring tools, the 4 game library tools, and `start_drydock`, and refusing `add_reference_from_url`).

Because the names differ, both can be registered side-by-side without shadowing each other—but enable only one per session.

The launcher starts whether or not Drydock is running and stays alive for the session. If Drydock is closed or the connection is off, tools remain visible and prompt Claude to ask you to launch Drydock and enable the connection; once enabled, subsequent calls succeed without reconnecting.

### Start Drydock from Claude

The launcher exposes its own `start_drydock` tool, which works only after you launch Drydock manually at least once on that machine. Each manual start writes a record to your settings folder containing the app location and SHA-256 fingerprints of its executable code files:

- The executable binary
- `resources/app.asar` (or `dist/main/main.js` from a checkout)
- The two worker scripts, script-sandbox `.wasm`, and core `.wasm` alongside it

`start_drydock` launches only the recorded executable—never a path supplied by Claude—and waits for the app to connect. If any recorded file changed (for example, after an update), it refuses to launch until you start Drydock manually again. In a checkout, it launches Electron against the current build, so launch manually once after rebuilding.

The build also embeds fingerprints of the worker files and both `.wasm` files inside Drydock; Drydock refuses to start if any of them were modified.

### Turn off the connection

Disable the connection via either:

- **Turn off** in the **Help › Connect AI Assistant…** dialog
- Clearing **Allow AI assistants to connect** in **Edit › Preferences… › AI Assistant**

While turned off, no socket or pipe listens.

### Connection security

Only your local OS account can connect. The app listens on a local IPC socket (a named pipe on Windows), never a network port, and clients must prove possession of a token stored in the settings folder.

The token itself never crosses the wire: the launcher sends a random nonce plus an HMAC keyed by the token, and the app replies with an HMAC under a separate domain label over that nonce and its own fresh nonce. A process hijacking the pipe name after a crash cannot forge the response, and the launcher skips endpoints whose owning app process has exited.

## Standalone server

Use `drydock-files` to operate on `.SoH` files without running the desktop app. (To drive the open desktop app, use `drydock`; see [Connect Claude Code to the app](#connect-claude-code-to-the-app).) `drydock-files` exposes 301 unique tools (omitting `get_selection`, the 4 mod authoring tools, the 4 game library tools, and `start_drydock`, and refusing `add_reference_from_url`), compared with 311 unique tools on `drydock`; enable only one per session.

The server lives in `packages/mcp` as TypeScript source executed via `tsx` from a checkout after `npm install` (no standalone package is built yet).

Register it with Claude Code (using the full path to your checkout):

```bash
claude mcp add drydock-files -- node <path to checkout>/packages/mcp/bin/drydock-mcp.mjs --root <your ship project folder>
```

`drydock-files` runs a single core instance in its Node.js process. WASM linear memory is capped at 4 GB per machine—Node's `--max-old-space-size` only raises the JavaScript heap. When a design hits 3.5 GB inside the core, edits that expand it are refused safely without modifying the design. Oversized mesh imports are likewise refused.

Importing a mesh peaks at roughly `0.6`–`0.9 KB` per triangle (highest when vertices are unshared; a 3,600,000-triangle mesh succeeded in testing on 2026-12-22). Before building geometry, Drydock estimates remaining memory at `1,000` bytes per triangle and refuses imports that won't fit, reporting how many triangles can be imported at once—decimate or split large imports into pieces.

Add it to Claude Desktop via `claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "drydock-files": {
      "command": "node",
      "args": [
        "<path to checkout>/packages/mcp/bin/drydock-mcp.mjs",
        "--root", "<your ship project folder>",
        "--allow", "<a design or reference outside it>"
      ]
    }
  }
}
```

Or run it directly from a checkout:

```bash
npm start -w @drydock-soh/mcp -- --root <full path to folder>
```

Always pass an absolute path because `npm` runs inside `packages/mcp`. Once running, launch the `start-guided-session` prompt in your client.

Server flags:

- `--root <folder>` (required) — confines reads and writes of designs, meshes, and images to this folder.
- `--allow <file>` — permits access to one specific file outside `--root` (repeat for multiple files), without exposing neighboring files. For a `.SoH` design, also allows its legacy `.drydock.json` sidecar if it is not a symlink.
- Only the user launching the server configures these flags via CLI or client config; paths outside `--root` are rejected.

### Overwriting changed files

`drydock-files` hashes each design file on open and save. Before `save_design` overwrites a file, it re-reads it and refuses with a message if another program modified it—pass `replace_changed: true` or choose a different path to proceed. Locked or unreadable files are also refused with the reason. A missing file is treated as safe to recreate. (In the desktop app, Drydock prompts in the active tab instead.)

Every file the open design was opened from or saved to in the current session is tracked as its own; all other pre-existing paths are treated as changed files.

Pass `copy: true` to `save_design` to write a copy while keeping the active file path and unsaved state unchanged.

In the app, MCP confirmation dialogs begin with `"Claude is asking"`. If unanswered after 20 seconds, Drydock tells Claude which prompt is waiting; saving resumes once you answer.

If Drydock cannot prepare the ship's companion notes (names, rooms, paint layers, joined faces, prop links), `save_design` writes nothing and reports why. Explain what would be omitted; with user approval, retry with `without_notes: true` to save without notes while keeping them (and unsaved state) open in memory. Before overwriting notes not originating from the open design, Drydock backs them up locally—and refuses to save if the backup fails. In the app, passing `without_notes: true` skips the confirmation dialog.

`save_design` also records current measured hull volume (not an undo step). It refuses paths ending in `.final.SoH` because only `finalize_design` writes final copies.

### File access during a session

Claude can request access to a single file outside `--root` using `request_file_access`. The client displays a confirmation dialog showing the full path and reason:

- Approving grants read/write access to that single file until the server exits (plus its legacy `.drydock.json` sidecar for designs, if not a symlink).
- Declining, closing, or timing out after 10 minutes keeps the file closed and prevents re-asking for that path until restart.
- After three refusals, no further requests are allowed for the session.

Only one prompt displays at a time (up to 10 prompts per session). Symlinks targeting another location are refused even after approval because the prompt did not show the target path. Claude cannot answer the prompt for you.

Protection relies on your client actually showing the prompt—auto-approval hooks bypass it. Network paths and folders are rejected before prompting. Because this uses MCP elicitation, clients without elicitation support reject requests; use `--allow` instead.

### Paths on Windows

In PowerShell, quote paths containing spaces and keep `--` before `node`:

```powershell
claude mcp add drydock-files -- node "D:\Drydock\drydock checkout\packages\mcp\bin\drydock-mcp.mjs" --root "D:\Drydock\my-ship"
```

In `claude_desktop_config.json`, escape backslashes (or use forward slashes) and do not wrap paths containing spaces in extra quotes:

```json
{
  "mcpServers": {
    "drydock-files": {
      "command": "node",
      "args": [
        "D:\\Drydock\\drydock checkout\\packages\\mcp\\bin\\drydock-mcp.mjs",
        "--root", "D:\\Drydock\\my-ship"
      ]
    }
  }
}
```

## Scripts

For multi-step workflows, `run_script` executes a short JavaScript program inside a QuickJS WebAssembly sandbox with zero filesystem, network, or process access. Scripts interact with the design exclusively through the curated `api` (inspect functions and tables via `tool_help` with `run_script`). All edits commit as one undo step; if a script throws or hits a limit, neither the design nor undo history changes.

You can store scripts inside the project folder for easy parameter tweaking:

- `file` — path to the script (replaces `code`). Drydock reads the file; the script itself cannot.
- `values` — plain JSON data exposed as `values`.
- `helpers` — helper files run first whose functions remain available.

Errors report the exact file and line number. File size is capped at 1 MB, and a single run accepts up to 16 helper files.

Edits inside a script return created part IDs (`const { id } = api.addShape(shape)`, or `made` for multiple parts, and `gone` for removed parts). In `apply_edits`, `as` names created parts so subsequent edits can reference `"$name"` (or `"$name.1"` for the first of several, and `"$name"` in a list for all of them).

New parts reuse the lowest available ID, including IDs freed earlier in the same script. Replies report created, modified, and removed IDs and note any reused IDs.

Rename parts with `api.setPartName(id, name)` (or `setPartName` in `apply_edits`). Invalid names emit a warning without aborting other work. List parts with `api.listParts(design)` and look up by name with `api.partsNamed(design, name)`. Part names survive `replace` rebuilds even if IDs change, and replies displaying new parts include their names.

Single-edit tools map to matching script functions (for example, `unite_parts` → `api.uniteParts(id, with)`). `tool_help` accepts script function names and documents any argument differences. Calls unsupported in scripts (such as `api.makeProp`) emit a note naming the proper tool without aborting the script.

Inside scripts, `design` includes companion data (names, links, live symmetry, overlay settings, textures, layers, and placed props). `api.applyEdit` and `api.applyEdits` preserve and clone that companion data; other API-returned designs omit it. Helpers such as `api.stationSets` read the current companion when omitted.

Scripts evaluate `design` lazily in batches: edits made between two reads form a group that builds once on the next read or at script end, applying live symmetry and linked copies across the whole group (and matching undo-step grouping). Calling `api.editWithSymmetry` explicitly disables automatic live symmetry for that group while keeping linked copies active.

Face numbers inside a script identify stored faces as of the last read (faces sharing a `group` form one user-facing face, including under live symmetry and linked copies). After geometry-changing edits, re-read the part before reusing face numbers.

Refused edits throw immediately so scripts can catch and handle them. Group rebuild failures (such as live symmetry producing a seam sliver) fail on the next read, discard the entire group, name the affected edits, and repeat in warnings.

Frequent reads on large parts with live symmetry are slow because each read rebuilds the part—batch edits before reading whenever possible.

All geometry edits share companion data captured at script start (for instance, setting an overlay to `never` and then moving the hull still moves the overlay—run the hull move in a second call to observe the new setting). Symmetry planes and linked copies are exceptions: updated planes or newly created linked copies take effect after the next read.

Scripts can generate images procedurally via `api.pixelsPng(width, height, pixels, palette)` (`1` byte/pixel gray, `3` RGB, `4` RGBA, or palette indices) and pass them directly to `api.addLayer`, `api.setLayerImage`, and `api.applyTexture` without touching disk (see guide step `texture-script`). `api.drawPicture(picture, opts)` renders `draw_picture` steps and returns `{ png }`. Picture budgets are capped at `20,971,520` total pixel-steps and `10 s` per run.

Scripts are limited to `1 s` of JS execution and `64 MB` of memory (API time is tracked separately with a `10 s` cap). Additional host limits:

- Single image call: `512 × 512` px max; per run: `1,048,576` px max.
- Single call payload: `8 MB` max; per run: `32 MB` max (designs passed to API functions and their images do not count).
- Retained API designs: `16` max, `128 MB` total max.
- Script files (project folder, `--allow`, or approved requests): `32 MB` total max.

### Rooms in a script

Script room APIs live in `packages/core-rs/src/api/interior.ts` and `packages/core-rs/src/api/hands.ts`:

| Category | Edits | Questions |
|---|---|---|
| Rooms (`interior.ts`) | `makeRoom`, `reshapeRoom`, `setRoom`, `removeRoom`, `moveRooms`, `resizeRoom`, `moveWalls`, `scaleRoom`, `splitRoom`, `mergeRooms`, `pairRooms`, `unpairRooms`, `keepInside`, `adoptRoom`, `fitRoomToWalked`, `setPlayers`, `regenerateInnerWalls`, `detachRoomPart`, `setPartRoom`, `syncRoomGroups` | `roomList`, `proposeRoom`, `roomSides`, `roomSpace`, `platformHeight`, `wholeFloor`, `roomContents`, `roomPlaced`, `snapPoints`, `paintLost`, `notRecovered`, `roomCost`, `roomCosts`, `gameLoad`, `twinOf`, `partPlaces`, `roomFloors`, `keepFit` |
| Interactive pulls & copies (`hands.ts`) | `pullRoom`, `roomToBody`, `duplicateRooms`, `arrayRooms`, `unlinkRooms` | `roomGrab`, `pullMeans`, `pullMade`, `netOfRoom`, `linkedWith` |
| Contents, saved rooms & lighting (`interior.ts`) | `placeOn`, `arrayContents`, `mirrorContents`, `alignContents`, `spaceContents`, `saveRoom`, `placeRoom`, `setPropFoot`, `bakeRoomLight`, `clearBakedLight`, `applyDimFixes`, `removeDimFix` | `contactOn`, `savedRooms`, `roomCopies`, `dimFixes`, `dimRoomNotes`, `lightFaces` |
| Hidden parts (`interior.ts`) | `letDrydockKeep`, `setRoomEdge`, `refitWalked`, `layBarrierFloor` | `ownedStates`, `roomEdges`, `voidTroubles`, `fitWalked` |
| Corridors & joints (`interior.ts`) | `addCorridor`, `editCorridor`, `findAnotherWay`, `addRoomLink`, `setRoomLink`, `removeRoomLink`, `closeGap` | `planFollow`, `findWay`, `wallsAt` |
| Lifts, steps & entrances (`interior.ts`) | `addLiftLink`, `setLiftLink`, `addSteps`, `markEntrance`, `unmarkEntrance`, `addEntrance`, `setFiringPoint` | `liftDependents`, `entranceDrop`, `bayFit`, `firingPoint`, `useFrame` |
| Crew (`interior.ts`) | `addUse`, `attachUse`, `berthHere`, `setSolid`, `keepAboard`, `layCrewPaths`, `keepCrewPaths` | `roomUses`, `solidityOf`, `overboard`, `crewSegments`, `pathScore`, `upAt`, `routeInShip`, `crewReach` |
| Checks (`interior.ts`) | — | `interiorProblems`, `unanswered`, `problemCauses` |

- Pass a room key (`room-1`) or any part ID inside it (`roomList` returns keys).
- `addRoom`, `editRoom`, `deleteRoom`, `addDoorBetween`, and `generateWalkPaths` are legacy untracked edits—corridors do not follow `addRoom` rooms until adopted via `adoptRoom`.
- Tracked rooms forbid `editRoom`, `deleteRoom`, `addDoorBetween`, `addWindow`, and `addWindscreen` because they bypass room metadata; refusals name the replacement edit or tool.
- `checkDesign` omits room checks; call `interiorProblems` separately.

## Blender

Blender runs as an independent MCP server; Drydock neither starts nor communicates with it. Register a Blender MCP server alongside Drydock so Claude can coordinate both.

Claude builds hulls natively with Drydock's tools. If you prefer modeling in Blender, export a mesh into the project folder, import it with `import_mesh`, and validate it in Drydock. Guide steps note whenever Blender is recommended and why.

## Guide step routes

This table maps every guide step to its workflow route. It is generated from `GUIDE_STEPS` in `packages/core-rs/src/api/tables.ts` and validated by a test.

<!-- route-table:start -->
| Step | Id | Route | Why |
|---|---|---|---|
| References and scale | `references-and-scale` | native | Pictures lie in the scene as planes the hull is judged against, and the size is arithmetic on a few limits of the game. |
| What the ship must carry | `ship-roles` | native | The game's report, worked out by Drydock, says what each choice does to the ship before it is made. |
| Place the entrances and cockpit | `anchor-entry-and-cockpit` | native | A marked entrance and a plain room are kept in the design, move with it, and can be tested against the hull after every change. |
| Hull form | `hull-form` | native | Drydock's hull tools build the shape in the design itself, where each change can be seen, measured and undone. |
| Hull detail | `hull-detail` | native | Each hull tool makes one kind of change, relights the faces round it, and refuses what would leave slivers or holes. |
| A hull from Blender or another program | `hull-from-blender` | blender | The user models in the program they know; Drydock reads the file, checks it, and does all that belongs to the game. |
| Landing gear | `landing-gear` | native | Drydock makes every state between landed and flying from the hinges and slides you name, and its checks look at both poses. |
| Freeze the shape | `shape-freeze` | native | Renders, notes and scores come from the open design. |
| Texture: read what is wanted | `texture-brief` | native | Reading references and asking the user needs no tool but the renders. |
| Texture: block in the color | `face-colour` | native | Paint is a face's own color, set with paint_faces. No picture is involved. |
| Texture: what carries what | `texture-carriers` | native | Every carrier is made with Drydock's own tools, and palette_report and memory_breakdown give the costs. |
| Texture: UVs and density | `texture-uvs` | native | Drydock unwraps, marks seams, packs and measures density and stretch itself. |
| Texture: make the picture | `texture-picture` | native | Drydock paints a texture in layers: fills, masks by face and by the shape of the ship, and pictures it draws from a list of steps. The game gets the sheet the layers make. A picture painted in another program comes in as a layer too. |
| Texture: trim sheets, lettering, displays and lines | `texture-sheets` | native | Strips, texts, displays, marks and panel lines are kept as settings, and Drydock draws them and places them on the faces. |
| Texture: draw a picture in a script | `texture-script` | native | A script works out or asks for the pixels, and a layer or a new texture takes the PNG as it is. No file and no other program is needed. |
| Texture: finish, light and glass | `texture-finish` | native | Finish is numbers on faces and corners, set with paint_faces and set_corner_glow, and render_view lights the result as the game does. |
| Texture: judge and mend | `texture-judge` | native | render_view draws the design with the game's light and its layers as they are, and the measuring tools name the cause. |
| Interior: rooms | `interior-rooms` | native | The room tools make a room with its walkable space, walls, light and barriers, keep them right as the room changes, and name the mend for each problem. |
| Interior: floors and the ways between them | `interior-decks` | native | The game knows floors by their heights alone, and add_steps and add_lift make each way with the holes, doors and paths it needs. |
| Interior: doors and ways in | `interior-access` | native | join_rooms and add_entrance make a door with its switches, doorway and path in one step and cut the walls, and check tests each as the game does. |
| Interior: bays and holds | `interior-bays` | native | add_entrance makes a hangar door that opens from the cockpit, join_rooms an open bay without a door, try_ship_in_room tests a craft against the room, and set_room opens a store. |
| Interior: what stands in a room | `interior-contents` | native | Props, saved rooms and the arranging tools place and repeat things without a matrix, and set_collision makes the barrier a thing needs. |
| Interior: crew, stations and paths | `interior-crew` | native | add_station_or_berth makes a station or a berth with what it needs, generate_walk_paths lays the paths, and list_crew_roles and check_crew_route say who gets where and why not. |
| Interior: light | `interior-light` | native | bake_room_light works out what lamp faces give and writes it into the room's corners, and fix_dim_room offers what a Dim room needs. |
| Ship systems: volumes, modules and quality | `ship-systems` | native | set_volumes follows the rule of the game's own dialog, and systems_report gives the game's report at any quality. |
| Ship systems: FTL drives and the transporter | `ship-ftl` | native | check works out the drive and the capacitor by the game's formulas and names the figure that is missing. |
| Hull volume | `volume` | native | hull_volume gives the game's three estimates and says which one decides; the last gains are made by finalize_design on a copy only. |
| Memory | `memory` | native | memory_breakdown counts both as the game does, by part type and by picture, and room_cost does it by room. |
| Final copy, library and test in the game | `test-in-game` | native | Finalize runs in Drydock and writes the copy; saving to the library and flying the ship are the user's to do. |
| Working on a ship that is there | `other-ships` | native | Everything here is reading the open design, and asking. |
<!-- route-table:end -->

## Limits

Drydock enforces preflight safety limits and reports which limit triggered on refusal.

### Shapes and rooms

- Round shapes: `3`–`256` segments; spheres: `2`–`128` rings; torus tubes: `3`–`128` sides (refused with `"must be a whole number from 3 to 256, got ..."`).
- Profiles: `revolve` max `128` corners; `extrude` and `loft` max `512` points; loft sections max `8,192` points total; `array` max `1,000` copies.
- Room footprints (`addRoom`, `add_room`, `apply_edits`): max `512` points (`"a footprint may have at most 512 points, got ..."`).
- Room void builder accepts up to `512` outline corners; void repair fills holes up to `512` corners and `4,096` open edges total.
- Across community samples and archive designs, rooms needing void rebuilds have at most `12` floor triangles.

### PNG images

- Per-call decode/draw budget: `67,108,864` pixels (`2^26`, four `4,096 × 4,096` images), including generated sheets.
- Headers are checked prior to decoding, rejecting decompression bombs early (`"one call may decode and draw at most 67,108,864 pixels"`).
- Applies to `markingLayer`, `bakeAtlas`, `fitToReference`, and `compare_with_reference`.
- `plan_textures` and `paint_atlas_sheet` enforce a `67,108,864`-pixel TypeScript preflight budget (PNG headers plus generated texture sizes before drawing)—for example, refusing 100 generated `4,096 px` textures before drawing any (`"would draw 16,777,216 pixels, and with the 67,108,864 already counted in this call that is over"`).
- Inside the core, `planPalette` uses its own larger `125,829,120`-pixel budget (`PLANNER_CALL_PIXELS`: 15 × `2048²` sources plus 15 × `2048²` sheets), while `bakeAtlas`, `markingLayer`, and `fitToReference` use `67,108,864`.
- Lettered-texture estimates derive from text length (guaranteed ≥ actual size).
- Tall `wallPanels` textures (height > width) may exceed their estimate; Drydock checks actual size immediately after drawing and aborts if exceeded.
- PNGs with multiple `IHDR` headers are rejected so header dimensions always match decoded dimensions.
- In scripts, per-API-call PNG cap is `33,554,432` pixels (excluding images embedded in designs passed to the call); full-run cap is `67,108,864` pixels (`"one call in a script decodes at most 33,554,432"`).
- Generated script textures also count toward the `67,108,864`-pixel run cap and drawing budget.

### Triangles

- Safety limits are `10×` the game's capacity (not game limits).
- The game holds up to `120,000,000` bytes of design memory, and Finalize refuses from `121,200,000` bytes. Edits never refuse solely for memory size—warnings note when Finalize will refuse.
- At half a 235-byte flat quad per triangle, `10×` the game limit equals `10,212,765` triangles—the per-call and per-shape-list cap (`"one list of shapes may build at most 10,212,765 triangles, Drydock's safety limit"`).
- Multiplying builders (such as `array` and `loft`) preflight counts and refuse before building.
- Scripts allow up to `40,851,060` total triangles across all API builds and edits (`4×` the single-call cap).
