# Claude tools (MCP)

With the Claude tools, Claude or a different MCP client can work on a design in Drydock. The tools can do these tasks:

- Open and save `.SoH` files.
- Do the checks of the game, and explain each problem.
- Make the edits that the [core library](library.md) gives.
- Render views and read the numbers back.

Each edit is one undo step. Each reply tells which check problems the edit added or fixed. The check always includes the notes about operators in incorrect positions. For example, an operator sits at the floor, stands above the floor, faces away from the screen, or has a similar incorrect position. The list of added and fixed problems of each edit also counts these notes.

`check` first tells if the ship is ready for the game. Then it gives one line for each cause, the worst first: what stops the ship, what goes wrong in play, and what only shows. Each line has the number of its first problem, the rooms, and the repair if there is one. `explain_problem` takes the number. Findings that nobody would see in play are only counted.

With `details: true`, `check` gives each problem on its own line. It also counts the problems of the interior and names the five worst rooms, each with its first problem. `list_rooms` shows all of them.

`check` does not list the problems that the user ignores on the Launch tab. One line tells how many there are, and `ignored: true` lists them. Claude cannot ignore a problem, but it can tell the user how.

## Tool list size

A client that loads all the tools sends the full list with each request. Thus the list is short:

- An input with a structure has a short form in its description. For example, `{ part: int, faces?: 'all' | int[] }` is an object with a part id and, optionally, faces.
- A long description of an input has a shorter text in the list. The full text is in `tool_help`.
- `tool_help` gives all the data of one tool: each limit of its inputs, and the cases that occur less frequently. It also gives the arguments of an edit for `apply_edits` and `run_script`, and the options of each texture that Drydock draws.
- The server instructions tell one time what is true for all the tools.

The list has less than 225,000 characters (approximately 50,000 tokens). A test holds this limit. It is best to use a client that does not load all the tools at the start:

- **Claude Code.** It does this by default. It loads only the names of the tools and the server instructions, and finds a tool when it is necessary. Refer to [Scale with MCP tool search](https://code.claude.com/docs/en/mcp#scale-with-mcp-tool-search).
- **Claude desktop app.** It has a setting for each conversation. With Auto, which is the default, Claude selects the connectors to load. With On demand, Claude searches for them. Refer to [Manage Claude's tool access](https://support.claude.com/en/articles/13730515-manage-claude-s-tool-access). That page does not tell if the setting also applies to desktop extensions.
- **Claude API.** It loads all the tools if you do not set `defer_loading`. Set it in the `default_config` of the `mcp_toolset`, and add a tool search tool. Refer to [Tool search tool](https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool).

Drydock does not send a small list first and add tools later. MCP has a message for this (`notifications/tools/list_changed`), but [not all clients obey it](https://github.com/anthropics/claude-code/issues/88483).

## Files

`open_design` and `save_design` take a relative path from the project folder. Thus the same path always opens and saves the same file. Each other tool takes a relative path from the folder of the design's file. Examples are a picture from `render_view`, a script and a reference picture. A new design has this folder after its first save. Before that, and for a design outside the project folder, the path is from the project folder. A file to read that isn't there is looked for in the project folder. Every answer that names a file gives its full path. `get_design_summary` begins with `File:` and `Project folder:`. Which files may be read and written does not change with this: refer to [File access during a session](#file-access-during-a-session).

## Companion

The companion is the data that the game has no place for: the rooms and joints that Drydock keeps track of, station-set changes, saved route probes, the list of textures with their layers, and the choice of Hull or Mesh for new shapes (refer to [Import and export](guide/import-and-export.md)). It is inside the `.SoH` file, after the data that the game reads. `open_design` reads it, and `save_design` writes it in one operation with the design. For the rules, refer to [Lost work](guide/lost-work.md).

- **Ships saved outside Drydock.** The companion is not in the file. If there is a copy on the PC, the app asks the user. `open_design` then tells Claude what the copy holds, for example "12 rooms and 3 named parts", and its time. In the standalone server, Claude asks the user, then calls `open_design` with `put_notes_back: true`. In the app, the user can also click **File › Restore Notes** later. Each is one undo step.
- **Companions from a newer Drydock.** The design opens with a warning. Drydock refuses the room, joint, station-set and probe edits. A save keeps the companion as it is.
- **`.drydock.json` files.** An earlier Drydock wrote such a file adjacent to the design. `open_design` reads it if there is no companion in the design. `save_design` puts the data into the design and gives the file the name `.drydock.json.old`. It does the same with the file of a different design at the location of the save, so that its entries do not go into this design by part id.
- **Unreadable `.drydock.json` files.** Drydock does not change such a file. Drydock refuses the same edits as above, until you correct or remove the file and open the design again.

If you save in a different folder, `save_design` also changes the paths to the prop libraries, so that the props find their libraries from the new folder.

The interior tools use the companion. For the rooms themselves, refer to [Rooms and crew](#rooms-and-crew).

- `check_crew_route` follows the crew route between two rooms, parts or points, or along a saved probe (by its name). It can test one door as locked, or a lift at one stop. It tells why the route fails.
- `list_station_sets`, `list_routes` and `list_crew_spots` read the station sets, the saved probes and the position where each crew member stands or sits. One answer of `list_station_sets` or `list_crew_spots` lists a maximum of 20. With `offset`, Claude gets the next ones.
- `set_station_set`, `save_route`, `delete_route` and `delete_broken_records` change the companion. Each change is one undo step.

A guide gives the steps, from the references and the scale to the test in the game. The guide is available as the resource `drydock://guide` and as the prompt `start-guided-session`. The resource is an index, with one or two lines for each step. `get_guide` with the id of a step gives that step in full, so Claude reads a step only when it gets to it. The steps that give a ship or an object its surface are pages of one procedure. Refer to [Texturing](texturing.md). Claude does the steps in sequence and shows its work. Claude does not write over a file if you do not tell it to.

## Edit points, edges and faces

A face is what you click in the app: one triangle or quad, or several that are joined. The number of a face is the lowest number of the triangles and quads that are stored in it.

`list_faces` gives the faces of a part. For each face it gives the number, the size, the direction, the center, the number of corners and the number of holes. The largest faces come first. With `near`, the faces that are nearest to a point come first. With `facing`, it gives only the faces that look in one direction. It shows 20 faces and tells how to get the others. With `numbers`, it also gives the corner points of the faces.

A face number in an edit tool means the full face. This is also true for the texture and UV tools. There are two exceptions:

- `set_face_attributes` paints a full joined face. But if two loose triangles only look like one quad, it paints only the triangle that you give.
- In a script, the texture and UV edits use only the stored faces that you give. This is also true in `apply_edits` after an edit that changes the shape.

`join_faces` makes faces that touch and are flat into one face. `join_flat_faces` does this for all the flat areas of a part. The two tools do not change a triangle.

Claude can also edit the points, edges and faces of a part:

- `move_elements` moves them by a transform. With `uv: 'correct'`, the texture stays in its position and the points move across it. With `falloff`, the points around them move too, and less with the distance. Refer to [Hull shape](guide/hull-shape.md).
- `slide_elements` moves points along an edge, or edges along the faces adjacent to them. Refer to [Hull shape](guide/hull-shape.md).
- `knife_cut` cuts lines into the faces that are seen from a point or in one direction. Refer to [Hull shape](guide/hull-shape.md).
- `merge_points` merges points at their center, at the first or the last point in the list, or each connected group at its own center.
- `merge_by_distance` merges the points that are closer together than a given length.
- `dissolve` removes points, edges or faces and joins the faces around them. The outline does not change.
- `delete_elements` deletes the faces that use the given points, edges or faces. A box takes each face that is fully in it. Thus a shape that is only partly in the box stays, but it is open. The reply tells you which part is open then, and at which places. To delete a full shape, give one of its faces: `{ "seed": 6, "maxAngleDeg": 180 }`.
- `cut_part` cuts a part with a solid. If a different part goes through the new hollow from one side to the other and fills 30% or more of it, the reply tells you which part, and how much it fills. An example is a hangar that you cut out of a hull, with an armor belt that goes through the same place. `check` tells you this also, for each cut that a part keeps a record of. The reply does not name a turret in its well, landing gear in its bay or a door in its frame.
- `check` and `find_shape_faults` tell you which hull parts are open, and at which places. When many are open, they give the places for the first few only. `find_shape_faults` with `part` lists the open edges of one part. Drydock does not look for faults in the joins of an open part. When an edit opens a part, the reply tells you this. A later edit near that part tells you one more time.
- `shade_faces` makes faces smooth or flat. `mark_edges` makes edges sharp or smooth. They change only the normals, and later edits keep the result. The reply counts the edges that cannot keep a mark, and tells why. Refer to [Curves and edges](guide/curves-and-edges.md).

If live symmetry is on for a part, the edits of Claude use live symmetry, and the reply tells you this. `keep_symmetric` turns live symmetry on or off for a part, as the switch in the header of the app does. If the two halves of the part are different, Drydock refuses the call. But the call can also tell Drydock to make the part symmetric from its kept half. Then Drydock does this in the same undo step.

Tools for full parts:

- `add_part_of_type` adds a shape at a position that Claude gives, with the same builders as the Add menu. `place_kit` places a kit piece, `import_mesh` imports a file (`offset` moves it), and `copy_parts_to_point` copies parts in the design.
- `join_parts` and `separate_parts` do Join and Separate. `extrude_edges` extrudes edges.
- `hide_elements` hides and shows faces, as H does in edit mode.

The 3D cursor, the pivot, the orientation and the clipboard are yours. The tools of Claude do not use them.

In the app, `get_selection` also gives the points, edges or faces that you selected in edit mode, in the form that the edit tools take. For more than 100 faces, 40 edges or 100 points, it gives only their count.

## Textures and layers

A texture can have layers. The game gets only the sheet, which Drydock draws from the layers. Refer to [Painted textures](guide/painted-textures.md) in the app guide. For the procedure that uses these tools, refer to [Texturing](texturing.md). Each tool in this list makes one undo step:

- `start_texture_layers` starts the layers of a texture. The picture of the texture becomes the bottom layer, and an empty paint layer is above it. A texture of the game becomes an image of the design. Its size can change, and the note gives the two sizes.
- `add_layer` adds a layer. The kind is `paint` (empty), `fill` (one color or a gradient), `image`, `text` or `screen` (a display). A text or a display keeps its settings, and you can change its words later. Its font is `sans`, `lcars` or a font file. For an image layer, give the PNG file as `image`, next to `layer` (not inside it). `like` copies a layer of the same texture. `at` is the position from the bottom, and 0 is the lowest. `mask` sets where the new layer shows, as in `set_layer`.
- `set_layer` changes the name, the opacity (0 to 1), the blend, the fill, the text, the display, or the mask. It also shows or hides the layer. For a text or a display, give only the fields that change. The mask is one of these:
  - `{ faces }`: the faces that the layer shows on.
  - `{ rules, noise, faces }`: places that Drydock finds from the shape of the ship, in feet. Each rule has a `kind`: `outer-edge`, `inner-corner`, `height`, `facing` or `faces`. `how` tells how the rule goes with the rules before it: `both`, `either` or `not`. `noise` makes the borders of the mask rough. For example, `{ "rules": [{ "kind": "outer-edge", "within": 0.3 }], "noise": { "size": 0.5 } }` shows the layer near the outer edges. The reply tells how much of the faces the mask covers. The mask adds no shadow and no light. For more, see [Painted textures](guide/painted-textures.md).
  - `null`: the layer shows everywhere.
- `set_layer_image` replaces the pixels of a paint layer or an image layer with a PNG file.
- `draw_picture` draws a picture from simple steps and puts it on a new layer, in an existing layer, or on faces (see below).
- `move_layer` puts a layer in a different position, counted from the bottom.
- `remove_layer` removes a layer. The only layer of a texture stays.
- `resize_texture_layers` gives all the layers a new size, from 1 to 2048 pixels for each side, in any shape.
- `commit_texture` draws the layers of one texture onto its sheet. `depth` and `dither` change how the sheet is stored from then on. With `depth` 32, the sheet keeps all its colors.
- `commit_all_textures` draws all the sheets that are out of date, as **Commit** does.

`add_layer` and `set_layer_image` refuse a PNG file of another size than the layers. The message gives the two sizes. To use such a file, set `fit`: `resample` stretches the picture over the full layer, and `middle` puts it in the middle with its own pixels. If the picture is larger than 2048 pixels, Drydock first makes it smaller to this limit, also with `middle`. These two tools do not change the file that they read.

**Pictures from steps.** `draw_picture` draws a picture of any size, from 1 to 2048 pixels for each side. No file and no other program is necessary. Claude gives a list of steps, from the bottom to the top. Each step makes a gray from 0 to 1 over the full picture, and puts a color, or a ramp of colors, on the picture with it. These are the steps:

| Step | Description |
|---|---|
| `fill` | the same value everywhere |
| `gradient` | a change from one place to another, or from a middle to a rim |
| `noise` | soft spots, thin ridges, patches, or the borders between patches. A size that is long in one direction makes streaks |
| `lines` | lines at a constant spacing and at any angle |
| `threads` | two sets of threads that go over and under each other |
| `shape` | a box, an ellipse, a polygon or a path: one, some, or a grid of them |
| `scatter` | many copies of a shape at random places, with different sizes, angles and grays |
| `blur`, `levels`, `warp` | a change to an earlier step or to the full picture: softer edges, more or less contrast, or irregular lines |

A step has a blend and an opacity, as a layer does. A step can have a name. A later step can then use it as a mask.

- The picture repeats without a seam, unless `repeats` is `false`. To make this possible, Drydock can change a spacing a small quantity. The reply tells you when the change is more than 2%.
- The lengths are in pixels. If Claude gives `px_per_ft`, they are in inches, and the details have their correct size on the ship.
- The same steps always make the same picture.
- With `texture`, the picture becomes a new layer. With `texture` and `layer`, it replaces the picture of that layer. With `faces`, it becomes a new texture on those faces. Without these, Drydock only draws the picture and shows it to Claude, and the design does not change.
- Drydock refuses a list that is too much work for one call, and tells Claude what to make smaller. In the app, a large picture is drawn in its own thread, and you can continue your work.
- The steps make no shade and no highlights. The light in the game makes them.

A change of a layer does not change the sheet until a commit or a save. But `render_view` draws the layers as a save would draw them, and it does not change the design.

**Other image programs.** `render_u_v` takes `texture`, the id of a texture, in place of `faces`. It then draws the UV layout of the full texture at its own size, with no background. With `picture: true`, the picture of the texture is below the lines. `save_png` is the name of a new PNG file for the picture. Drydock does not write over an existing file. `save_png` also works with `faces`.

**Save.** `save_design` first draws the sheets that are out of date. This makes no undo step. Then it writes the layers as PNG files in the `textures` folder. Its reply tells you:

- which colors changed, when a sheet could not hold all the colors
- which texture keeps its last sheet, and why
- which layer went into a file with a new name, because Drydock cannot safely replace the old file
- which layer could not be written. The design then still has unsaved changes.

In the app, a file saved by another program comes in by itself (see [Painted textures](guide/painted-textures.md)). The standalone server does not look for such changes while the design is open. Use `set_layer_image` with the changed file.

**Image shape.** The size in `apply_texture` is the width of one repeat, and the height follows the shape of the image. Only the projection `facing` makes a repeat as high as it is wide, as the game does. If Claude makes the UVs for an image before it puts the image on the faces, it uses the projection `keep`. The generated textures of `paint_atlas_sheet` can have a different width and height (`sizePx` and `heightPx`), from 1 pixel.

## Sheets, marks and panel lines

For the procedure, refer to [Trim sheets, lettering, displays and lines](texturing.md#6-trim-sheets-lettering-displays-and-lines). Each change is one undo step.

| Tool | Description |
|---|---|
| `list_sheets_and_marks` | Lists the textures in layers, the trim sheets, the marks, the panel lines, the design colors and your screen styles. With `texture` or `part`, it gives all the data of one. A long list shows 40 items of a kind and tells how many more there are. It changes nothing. |
| `set_trim_sheet` | Makes a trim sheet, or changes its strips. |
| `mark_strips` | Makes a trim sheet from a finished picture: it marks the strips and pieces of the picture. Without `strips`, it proposes them and changes nothing. |
| `map_to_strip`, `snap_u_vs_to_strip` | Put faces on a strip, or move UV islands to a strip. Without `strip`, `map_to_strip` puts each run of faces on the strip that fits it best. |
| `copy_to_other_side` | Copies a part to the other side. Its text and pictures are not mirrored. |
| `add_screen`, `set_screen_style` | Make a display on faces, and a display style of your own. |
| `design_colors` | Lists or sets the colors that have a name. With `repaint: true`, all that uses the color changes with it. |
| `render_texture` | Shows a texture as a flat picture: its layers, or with `game: true` the sheet that the game gets. It shows a picture that is more than 1024 px at 1024 px, and gives the true size. With `size`, you set this limit, up to 2048. |
| `add_lettering`, `set_lettering` | Put lettering or a picture on flat hull, and change it later. |
| `place_decal`, `copy_to_decal` | Put a picture on faces as a decal, or copy an area of the hull to a decal. |
| `make_ship_light` | Makes parts into lamps that follow the light switch of the ship. |
| `add_panel_lines`, `edit_panel_lines` | Draw panel lines, and move or remove them. |

- **Strip names.** To change a trim sheet, Claude gives the names of all the strips from top to bottom, and for each strip only the values that change. The tool removes a strip that is not in the list. If faces show that strip, `into` must tell where they go.
- **Trim sheets from finished pictures.** A finished picture can be a trim sheet. Drydock keeps the strips with the texture and does not change the picture. If you move the edge of a strip, the faces stay where they are, unless Claude sets `refit: true`.
- **Strip size.** With `lay: "proportions"`, the strip has one scale in the two directions, thus nothing is stretched. With `fit`, the strip is stretched across the height of the faces. This is good for flat colors and lines. With `true`, the strip has its true size. Faces that are taller than the strip are then cut only if you agree.
- **Fonts.** Claude gives the name of a `.ttf` or `.otf` file. Drydock copies the file into the `textures` folder of the design when the design is saved, and does not write over a file. The maximum size is 8 MB.
- **Dry run.** `add_lettering` and `add_panel_lines` take `dry_run: true`. They change nothing. `add_lettering` tells if the mark fits, the largest height that fits, and which faces have room. `add_panel_lines` tells how long each line is, or why Drydock cannot draw it.
- **Display style.** It has no default. Claude must take it from your references or ask you.
- **Approval.** Claude asks before it repaints all that uses a color, gives a new color to other lenses, or makes lines again that you cut by hand.
- **Palette.** The tools that can need a free slot take `make_room`.

In `apply_edits` and in scripts, these edits have different fields. `tool_help` with the name `apply_edits` or `run_script` lists them. In a script, `api.markSpot`, `api.flatAreas`, `api.previewPanelLines`, `api.renderTexture` and `api.uvIslands` have the companion as the second argument. Give `null`, and they get the companion of the design.

## Slots, finish and UVs

- `add_texture` and `preview_texture_import` bring a picture in, with `depth` and `dither`. `apply_texture` puts a texture on faces. It takes the same two fields for a new picture, and tells Claude when Drydock makes a picture smaller to the limit of 2048 pixels.
- `pack_palette`, `palette_report`, `replace_texture_image`, `move_palette_slot`, `merge_palette_slots`, `free_palette_slot` and `pin_palette_slot` work on the slots.
- `paint_faces`, `set_corner_glow`, `set_effect_intensity` and `set_system_effect` do the work of the Finish group.
- `uv_islands` and `render_u_v` show the UVs. `unwrap`, `project_u_v`, `strip_u_v`, `pack_islands` and `atlas_textures` lay them.
- `mark_seams`, `seams_from_angle`, `clear_pending_seams` and `pin_u_vs` set what the next unwrap uses.
- `transform_u_v`, `stitch_u_vs`, `weld_u_vs`, `align_u_vs`, `flip_u_vs` and `snap_u_vs_to_texel` move UVs. In `pack_islands`, `overlaps: 'separate'` is the switch Separate overlapping islands.
- `set_texel_detail`, `set_own_texels` and `set_follows_hull` set the marks of faces and overlays.

## Reference pictures

Claude can also read and place the reference pictures:

- `list_references` gives one line for each picture.
- `read_reference` shows one picture.
- `add_or_change_reference` adds a plane for a PNG or JPEG, on the front, back, left, right, top or bottom view. It keeps a PNG copy in the `references` folder of the design. It can also move, resize, lock or hide a plane.
- `measure_reference` measures a drawing or a photo by the pixel. It shows a region enlarged with a ruler, or finds the edges along a line, or gives the outline at many stations. With a scale, the answers are also in feet. It changes nothing.

You can also add a picture with Add picture… or Add from link… in the app. Claude can use `add_reference_from_url`. Only the server of the app has this tool. You approve the links from Claude in the same list as your own links. The standalone server tells Claude to use the app. Claude can read the files in the `references` folder.

`add_reference_from_url` refuses the hosts of a local network before it sends a request:

- localhost, and names with no dot
- names that end in `.local`, `.lan`, `.internal` or `.home.arpa`
- loopback, private, link-local, multicast and broadcast addresses, also when a name resolves to one of them
- a name that the filter cannot resolve.

The filter makes such a download more difficult. It is not a guarantee. When you use Add from link… yourself, it accepts any https host.

## Linked copies and sketches

- `duplicate_linked` makes a linked copy of a part, as Alt+D does.
- `unlink_part` removes a linked copy from its group.
- `list_sketches` gives one line for each sketch.
- `set_sketch` draws, erases, hides or locks a sketch. Its reply ends with the id of the sketch.
- `remove_sketch` removes a sketch.

## Doors

- `make_door` does the work of [Make Door and Edit Motion](guide/doors-and-windows.md). Give it the id of a door to build that door again. `motion`, `preset`, `access`, `sides`, `helpers` and `states` are all optional.
  - `helpers: false` leaves out the doorway void, the hull void and the walk path.
  - `states: false` keeps each state as it is, and `states: true` builds states 1 to 10 from the motion. If you leave it out, Drydock builds them. But a door that kept its own states keeps them until Claude gives a motion or `states: true`. Drydock refuses a `motion` together with `states: false`.
- `add_door_to_raw_rooms` cuts the wall and makes a door of 38 × 80 in, or 40 × 80 in to the outside. The minimum is 38 in wide and 2 m high.
- `set_door_or_gear_state` puts a door in a state (0 is Closed, 10 is Open), for example before a `render_view`.

## Turrets

A turret is one part to the game. It has a gun outside and a place for a gunner inside.

- `make_turret` makes Mesh and Hull parts into one turret. Drydock proposes the pivots, the axes and the muzzle, and picks the gun if you do not name it. With `dry_run: true`, it tells this and changes nothing. Hull parts that become a turret are not hull, thus the hull volume decreases.
- `set_turret` with only the id gives the pieces, the points, the range, the gunner and the direction of the gun. It changes nothing. With `points`, it moves where the turret turns, tilts and fires. With `gunner`, it places the gunner and the screen. Give `gunner.on`, a point on a floor. When a person sits down there, the gun turns to the direction that the person faces. With `drop_frames: true`, it removes the firing and reloading frames. The game does not show these frames on a ship.
- `edit_turret_piece` with `action: 'out'` gives the base or the gun as a Mesh part, to model on. With `action: 'in'`, it makes Mesh and Hull parts the base or the gun. The pivots and the muzzle stay. The first gun of a turret that had none is different: Drydock proposes its gun pivot, muzzle and direction from its shape, and removes a gunner camera that you set.
- `check_turret_arcs` tells where the turret can shoot, against its own ship. It gives the clear share and the share that hits the ship, a maximum of 12 blocked arcs, and the parts in the way. The `state` is `flight` (gear up, doors shut), `landed` (gear down, doors open) or `stored`. The map has cells of 6 degrees, or of 2 degrees with `fine: true`. If you change the design while the finer map is made, the answer gives the map of 6 degrees and says so. It changes nothing.
- To move only the gun outside, Claude uses `move_turret_piece` for the base and for the gun in one `apply_edits`. `transform_parts` moves the full turret: the place of the gunner and the screen go with it, but the seat and the console do not.
- `find_hinge_line` also gives the line through the edges of a base or a gun, for an axis.

Angles in these tools are in degrees. Turn is 0 as the turret is modeled, and positive is to the left of the gunner. Positive tilt is toward the base axis.

A player can aim in all directions. Crew fire only on the side that the base axis points to. Only an energy turret can hit its own ship, and Mesh parts do not stop a shot.

## Turrets and props

- `move_turret_piece` moves, turns, scales or mirrors one piece of a turret: `'base'`, `'gun'`, `'screen'` (the gunner screen) or `'gunner'` (the gunner's place). It takes the turret's id, the piece and a matrix, as `transform_parts` does. The other pieces stay where they are. A move of the gunner screen or the gunner's place also moves the parts of the turret's set on that side. It refuses `'screen'` for a turret with no gunner screen. Each call is one undo step. Refer to [Turret pieces](library.md#functions-for-the-app) for which fields each piece holds.
- `list_station_sets` lists a set for each turret too. The set is the parts near its gunner screen and its gunner's place.
- `define_prop` and `place_prop` take stations and consoles, their fittings (service panels, status displays, berths, posts, game tables, item spots, lights and name plates) and turrets. `define_prop` refuses other part types and gives the reason for each. After `place_prop`, the reply has a warning for each placed part that needs something: a panel tied to nothing, a weapon bay or FTL drive with 0 m³, or a second shield or sensor station that does not count.
- `place_prop` finds the room for a prop at its middle, and for a door prop the room on each side of the door. A side with no room keeps the library's groups, and the reply says so. The app finds the rooms in the same way.
- A tool that brings textures can be refused because the palette has no free slot. The refusal lists what can make room, with the cost. Claude asks you first. Then it sends the same call with `make_room`.
- `list_props` reads a library. It lists its props, and the placed props of the design with their standing.
- `place_prop` places a prop, linked or appended, at a spot or by a matrix. `room_group` gives its room and, for a door, `back_group` gives the room behind it. `duplicate_placed_props` places the same props again, linked.
- `define_prop` makes, changes and dissolves props in a library design.
- `reload_library` brings linked props up to date. `relocate_library` points to a new path of the same library. `make_prop_local` cuts the link of a placed prop.
- `list_props` names what each override of a placed part changed: shape, paint, module, crew spot, or a list of them. `revert_prop_overrides` gives all of them back.

## Landing gear

A landing gear can have pieces that turn on hinges or slide, and a piece can ride on a different piece. Refer to [Landing gear](guide/landing-gear.md).

- `preview_gear` tells what `make_gear` will do with a set of parts: the hull volume before and after, what does not move with them, and the size.
- `find_hinge_line` gives the line of a hinge from an edge, from two corners or from the edges round a round end.
- `make_gear` makes Mesh and Hull parts into one gear. `set_gear_motion` changes its hinges and slides.
- `gear_info` tells each piece and its moves, the box round it landed and flying, and whose each stored state is.
- `take_gear_apart` gives the pieces, or one step, as Mesh parts. `put_back_gear` puts them back and can add parts.
- `set_gear_step` lets Drydock make a step again, or leaves it without faces. `mirror_gear` makes the other side.

`check` also lists the problems that Drydock finds from the record of a gear.

## Tools for one option

Claude often reads only the name of a tool. Thus these options also have a tool with a name of their own. The tool with the option stays.

| Tool | What it does | The same as |
|---|---|---|
| `see_section` | Draws the ship cut at one station, with the gaps, depths and heights in feet. | `render_view` with `section` |
| `see_join` | Draws where two parts meet, from both sides, and tells what is wrong there. | `render_view` with `join` |
| `see_before_after` | Draws the ship before the last change and the ship now. | `render_view` with `before_after` |
| `see_loft_sections` | Draws the profiles of a loft, with numbered points. It makes no part. | `add_section_loft` with `preview` |
| `see_beside_reference` | Draws a reference picture and the ship beside it, at the same scale. | `read_reference` with `beside` |
| `measure_between_parts` | Gives the gap between two parts, or how deep one is in the other. | `measure` with `apart` |
| `unite_parts` | Joins two parts into one skin. | `cut_part` with the mode `union` |
| `replace_loft` | Makes a loft again from new sections and keeps the part. | `add_section_loft` with `replace` |

## Other fields

Some existing tools have more fields:

- `measure` takes a `corner` and gives the angle at that corner.
- `list_parts` filters by a palette slot (`material`), or by the slots of a different part (`like_part`).
- `compare_with_reference` with `from_planes: true` compares the design with the shown reference planes and gives a score. It uses the scale of each plane.
- `render_view` with `references: true` draws the shown pictures in the scene. Its description gives the names of these pictures.
- `render_view` with `models: true` draws the furniture that the game adds in a ship: a table and four chairs at each game table in a room, and a seat and a screen at each old-style console. The command console has a seat only. The game's designer does not show this furniture.
- `render_view` with `as_user: true` and `view: 'window'` draws the tab's display mode, with As in Game and its ship state.
- `render_view` with `ship_state` shows the ship as it is during play: `rest`, `flight`, `warp`, `wormhole+`, `wormhole-`, `wormhole0`, `damaged` or `shields`. The surface effects, the light of the engines and the shield bubble change with the state. The background is dark, because these lights do not show on a light background. The shield bubble is two times as large as the ship. To see all of it, give a `camera` that is far from the ship.
- `render_view` with `damage` (0 to 1) shows how a hull looks when it loses that part of its strength. Only faces with the hull surface effect show damage. If you do not give a `ship_state`, the state is `damaged`.
- `render_view` with `alert` (`green`, `yellow` or `red`) sets what the screens of the ship show. Large damage also causes an alert. The screens show the higher alert of the two.

- `render_view` with `save` also writes the picture to a PNG file. With `show: false`, Drydock only saves the picture and does not send it to Claude. Use this for a set of pictures that are for you: each picture that Claude gets costs tokens. `see_section`, `see_join` and `see_before_after` have the same fields. Refer to [Files](#files) for where a relative path goes.
- `see_join` with `height_ft` (1 to 5000) draws a join in pictures that many feet high, for a wider look. `render_view` takes the same field in `join`.
- `render_view` with `display` (`solid`, `wireframe` or `face_orientation`) sets the display mode. There is no X-Ray, because a render already shows each part. With `as_user: true`, it leaves out hidden parts and the parts outside your local view.
- `render_view` with a cut height in feet cuts the ship, as the height cut does. Do not use it with `cutaway`. With `view: 'window'` and `as_user`, Drydock refuses it while your tab has a cut.
- `render_view` with `look: 'edit'` draws the ship as the view does. `icon_parts` (`drydock` or `game`) selects the icons. The look `preview` shows the pictures of the ship in flight.
- `render_view` with `effects` and `effect_time` selects the state of the surface effects and the moment on the clock of the game.

The fields `models`, `ship_state`, `damage` and `alert` have no effect with `look: 'edit'`. The description tells you when this occurs. Drydock does not draw the smoke of a ship with large damage.

## Things and groups

Claude's tools know the same things as the View (refer to [Symmetry and copies](guide/symmetry-and-copies.md)).

- `list_assemblies` gives your groups, the hulls with their panel lines, and the stations, consoles and turrets with their sets. It counts the game's own parts, and lists them with `game: true`.
- `list_parts`, `get_part` and `get_selection` tell what a part is a piece of, and its group.
- `delete_part` and `copy_parts_to_point` also take what belongs to a part, and the reply says which parts. With `alone: true`, they take only the parts that you name.
- `name_part` gives a part a name. `hide_or_lock_parts` hides, shows, locks and unlocks parts with the flags of the game.
- `group_parts`, `set_group` and `ungroup` make, change and remove groups.

`transform_parts` moves the parts that it gets. Panel lines follow their hull. To move a station with its set, give the ids of all the set.

## Rooms and crew

These tools do the work of the [Interior](guide/rooms.md) tab. Claude uses the names of rooms, as you do. Each change is one undo step.

**Names.**

- **Room:** its name. If two rooms have the same name, use `#81`: the room that part 81 is in. The refusal gives these numbers.
- **Joint** (a door, an opening, a window, a lift, stairs or an entrance): its key, for example `link-4`, or its two rooms, for example `Galley - Hall`. `list_rooms` with a room gives the keys, with the place and the size of each joint. For a lift, it gives each stop in the form that `set_lift` takes.

Lengths are in feet. `tool_help` with the name of a tool gives all its inputs with their limits.

| Work | Tools |
|---|---|
| Look | `list_rooms` lists the rooms, those with problems first. With a room, it gives all about that room: size, joints, sides, uses, cost and what is wrong. `preview_room` looks at the space round a place inside the ship and tells what room it would make. |
| Make and change a room | `add_room`, `add_room_from_hull` (the whole inside of a hull part), `set_room_shape` (a different outline or height, or a scale), `resize_room` (moves one side), `set_room` (name, walls, light, gravity, crew use, storage, note, the inner walls of a room from a hull part), `move_rooms`, `split_room`, `merge_rooms`, `delete_room` |
| Platforms and edges | `add_platform` (a floor with its own gravity, by size, by corners or as a whole floor), `set_room` with `gravity_height`, `set_room_edges` (holds people at edges, or leaves the edges open) |
| Shape a room by hand | `pull_room_wall` pulls a wall, an edge, a floor, the rim of an opening or the end of a hallway, as you do with the mouse. `convert_room_to_shape` makes the shape of a room one that the hull tools can change. |
| Copy a room | `duplicate_rooms`, `array_rooms` (a row, also along a wall, or a ring). Linked copies follow each other. `duplicate_rooms` with `unlink: true` ends that. |
| Walkable space | `fit_walked_space` fits it to a modeled room, and tells how good the fit is. |
| Correct a problem | `fix_room` does the one thing that corrects a problem of a room. `list_rooms` with the room tells which. |
| Rooms made outside Drydock | `take_over_room` |
| Joints | `join_rooms` (a door, an opening, a window or a corridor), `add_corridor` (along a path), `set_room_joint` (the place, the size, with or without a door), `delete_room_joint`, `rejoin_rooms` |
| Floors at different heights | `add_steps` (stairs, a ladder or a ramp), `add_lift`, `set_lift` |
| Entrances and bays | `add_entrance` marks an entrance or builds it. `try_ship_in_room` tells if a ship, a box or a vehicle fits. |
| People | `add_station_or_berth` (a station, screen, seat, berth, post, launcher, runway or parking spot), `attach_to_object`, `set_collision` (how people meet an object), `generate_walk_paths`, `check_crew_route`, `set_firing_point` (where a bay fires from) |

**Platforms.** A platform is a room. All the room tools take its name, and `list_rooms` shows it below its room. Its edges are open until Claude holds them. The rim of an opening to space is open too, and it is not an edge: `set_room_joint` with `hold: true` keeps people from going over it.

**Turned rooms.** `list_rooms` with a room gives its corners in the axes of the room. If the room is not square to the ship, the first line tells how far it is turned, where its front points and the directions of its axes in the ship.

**Answers.** The answer of a change gives the result by name, the numbers of the new parts, the notes, the joints that came apart or joined again, and the new and corrected problems. An answer has a maximum of approximately 1,500 characters, also for a ship with 400 rooms. The last line then tells how many lines are left out and how to get them. `list_rooms` with `all: true` gives everything.

**Pulls.** `pull_room_wall` names a thing by its key, for example `p1.2` for a wall. `list_rooms` with the room gives the keys. As an alternative, Claude gives a place on the thing. The answer tells what Drydock made of the pull, and what else it could be. Claude can then undo the pull, and send it again with `as`.

**Doors.** No tool adds a door that you did not ask for. A corridor opens into its rooms.

**Outside openings.** In `join_rooms` and `set_room_joint`, `outer` gives the shape of an opening or a window at the hull. If you change the shape of the hull, Drydock makes the hole and the shaft again.

**Open bays.** `join_rooms` with `to: "outside"` and `by: "opening"` opens a room to space, in a floor, a ceiling or a wall. `shape` gives the outline, and `hold: true` keeps people from going over the rim.

**Dry run.** `move_rooms`, `pull_room_wall` and `fit_walked_space` take `try: true`. They then tell what would occur, and change nothing. `try_ship_in_room` never changes the design.

**Required settings.** `add_room` must have the walls (plain or none) and the light. If you did not say them, Claude must ask you. With `own_pictures: false`, the plain floor and ceiling show the texture of the walls and use no slots of their own (also in `add_corridor` and `set_room`). With `flat_color: true`, the plain walls, floor and ceiling have one flat color and no texture. The plain ceiling of a new room glows, because the game's room light does not reach a ceiling. `set_room` with `ceiling_glow` changes this, also in an older room. Give the shape in one way: a size, an outline with a height, parts that are there, or a place inside the ship.

**Rooms from existing spaces.** `preview_room` with a place about 3 ft above a floor tells the size of the space, the hull round it and the places where it is open. `add_room` with `inside` and the same place makes the room. In a closed hull, the inner faces of the hull are the walls. With `line: true`, the room gets a copy of these faces as its own. The walls must be `none`, because the space has walls.

### Crew walk

`walk_crew` runs the ship as [Preview](guide/preview.md) does, with a person at each berth, and changes nothing. You give the time on the ship in seconds, from 30 to 600. Without a time, it is 180. The walk stops before that time when each person is at a station or stays in one location. It also stops after 30 s of real time, or when you change the design. The answer then tells how far the walk got. You can edit and save while it runs.

The answer tells how many officers, crew and troops got to a station, and what the passengers did. It gives each trouble one time, with the persons, the part and the place. It does not give each step, thus the answer is short.

The walk always uses these conditions: the ship is on the ground with its power off, all bodies are the default human, and you are aboard as the commander.

### Room contents

- `place_on` puts things on a floor, a wall, a ceiling or another thing.
- `arrange_in_room` makes a row or a ring of copies, mirrors things across a room, lines them up or spaces them. One call is one undo step.
- `room_cost` tells what each room takes of the game's memory limit, the largest first.
- `save_room_to_library` keeps rooms as a saved room of a prop library. The open design must be the library. For the rooms of a ship, Claude saves the ship, opens the library, and gives the ship file as `from`. Then `save_design` writes the library. No tool makes a library: you make it one time for each project, with File › Prop Library › Open Prop Library in the app.
- `place_saved_room` places a saved room in a ship, mirrored with `mirror: true`. `list_props` lists saved rooms with the props.

Claude reads the note of a room and your words before it puts something in it, and uses your props first. It does not fill a room from its name.

### Room light

- `bake_room_light` writes the light of lamps and panels into the glow of a room's corners. Claude gives rooms by name, or parts.
- `clear_baked_light` takes this light off.
- `fix_dim_room` lists what can keep a Dim room bright: windows that glow and seats in bright light (not the seat of a transporter station, because its operator serves only people in the same room area). It changes nothing until Claude gives the keys to make or to remove.

Refer to [Light and gravity](guide/light-and-gravity.md).

### Rooms made outside Drydock

`list_rooms` marks such a room as "found". Claude can read it, but the tools that change a room refuse it:

> Galley was made outside Drydock, and Drydock doesn't keep track of it yet. Ask the user whether it may: its parts stay as they are. With a yes, call take_over_room, then this again.

- Claude must ask you first. After your yes, `take_over_room` takes the room, and its parts do not change. With `all: true`, it takes all the found rooms.
- `try_ship_in_room`, `fit_walked_space` with `try: true`, and `check_crew_route` also operate on a found room.
- `generate_walk_paths` leaves found rooms out, and names them. If all the rooms of the ship are found, it refuses.

After `take_over_room`, the parts of the room are yours, and Drydock does not make them again by itself. Thus:

- `resize_room`, `split_room` and `merge_rooms` operate if Drydock can read an outline from the walked space. They refuse a room that has no outline. Use a scale in `set_room_shape`, or change the model.
- `resize_room`, `set_room_shape` with an outline or a height, and `add_corridor` on a corridor that is there leave the walked space of the ship as it was, and the answer tells you. With `replace_walked: true`, Drydock makes the walked space again to fit the room. Claude must ask you before it uses this, and the setting in Preferences › Rooms does not change this. `fix_room` can then make the walked space again, or give the room the size of its walked space.
- `split_room` divides the walked space. The model of the walls stays whole.
- `delete_room` must have `parts`. With `true`, the parts of the room go. With `false`, Drydock only stops keeping track of the room, and its own parts stay. `contents: true` also deletes what stands in the room. Claude must ask you which one you want.

A room that is the inside of the hull does not move. Move the hull.

### Room tool refusals

A refusal tells the reason and ends with "Nothing was changed." If a name is not correct, the refusal gives the nearest names. If Drydock could not read the companion when it opened the design, all changes to rooms and joints are refused, because Drydock cannot save them. Open the design in the Drydock that wrote the companion, or correct or remove the old `.drydock.json` file.

## Systems, Finalize and the game library

These tools work on the volumes, the modules and the ship report, as the [Systems](guide/volumes-and-modules.md) tab does:

- `systems_report` gives the ship report of the game, with the lines as the game writes them. It uses the chosen quality of the design, or a quality that you give for this answer only. It also gives Min Quality, which Finalize uses, and the checks that Min Quality refuses when the chosen quality passes them. It changes nothing.
- `set_parts_quality` sets the chosen quality, from 1 to 255. Drydock keeps it in the companion. Min Quality does not change. To set Min Quality, use `set_design_properties`.
- `set_volumes` sets one or more volumes in the given sequence, by the rule of the dialog of the game. Over the hull volume, the other systems give volume: first the framework, then a share from each of the others. Under the hull volume, the framework gets the spare volume. The reply tells you what moved. With `rebalance: false`, Drydock stores the values as given, and refuses a sum over the hull volume. It refuses all values when the hull volume is not measured.
- `fit_volumes` fits the volumes to the hull volume measured now, by the same rule.
- `list_modules` lists the modules for one of the six design slots, or, with `part`, the modules for one station, console or turret. It gives the report lines that change with each module. It changes nothing.
- `swap_module` puts a different module in one of the six design slots, or, with `part`, in one station, console or turret. Give the module by its name or its id. The reply gives the report lines that change, and the check problems that start or stop. With `dry_run: true`, it changes nothing. For a second shield or sensor station, the reply says that the ship uses the first one's module, so the swap changes nothing yet.
  - With `part`, only the module changes. The shape, the place, the effect, the operator and the ties of the part stay the same. One call swaps one part. To swap two parts in one undo step, as the Module row of the app does, give `apply_edits` one `setPartModule(id, cid)` edit for each part.
  - `swap_module` refuses a part that has no module to choose (a helm, navigator, command or power relay station), a turret that an older version of the game saved, and a module of a different system. For a module of a different system, the refusal lists the modules that fit. Each refusal ends with "Nothing was changed."
  - A new FTL drive starts with 0 m³, and the reply has a warning about it. Give it volume with `set_volumes`.
- `set_station_pads` sets the pads of a transporter station: how many, or the place of each on the floor.
- `list_crew_roles` says who crews the ship: whether it can fly itself, whether an officer can run its orders, a row for each station, console and turret, the bays that crew can reach, the transporter and what it needs, the berths, the life support and the doors. It names the station that a missing flight job needs. It uses the chosen quality, runs the checks to find the stations that crew cannot reach, and changes nothing. Crew reach a station from a berth near it, along a clear straight line from a berth, or along the walk paths. Refer to [Stations and crew](guide/stations-and-crew.md).
- `hull_volume` gives the hull volume of the game, and tells you which of the three estimates decides it.

Each edit is one undo step.

**Finalize.** `suggest_hull_volume` tells what Finalize can do to increase the hull volume, and changes nothing. It gives the offset (less than one meter on each axis) and what the offset gains. `finalize_design` makes the final copy and writes it as `Name.final.SoH` next to the design file. It never changes the design. Refer to [Finalize](guide/finalize.md) for the steps.

`finalize_design` refuses, and writes nothing, in these conditions:

- The design has no file, or it has unsaved changes. Save it first.
- The design is a final copy.
- A check refuses Finalize, on the design or on the copy. The reply lists the problems and the step that caused them. Volumes over the hull volume are one of these problems: use `fit_volumes` or `set_volumes` first.
- The call gives `accept`. Finalize adds no boxes inside the hull: they do not work in the game.

In the app, `finalize_design` opens Finalize in the Launch column and does the pass there. Your own questions show in the tab: to save the design first, to replace a final copy that changed outside Drydock, and to write a copy near the size limit of the game. On the standalone server, `finalize_design` keeps a `.final.SoH` file that this session did not write, or that changed since. To write over it, give `replace: true`.

**Game library.** Only the server of the app has these four tools. They need the library hook, on Windows. Refer to [Finalize](guide/finalize.md).

- `save_to_library` opens Finalize at its library stage. If the design changed after its final copy was made, Finalize runs first. Nothing goes to the game until you click Save to library there, and then confirm in the window of the game.
- `list_library` gives your library, one design on each line. If the Library panel has a list already, it uses that list and sends nothing. If not, it sends one request, as Refresh does.
- `open_from_library` and `media_save` open the Library panel and ask you to click the button. You select the design or the media in the window of the game.

Each reply tells Claude what the game said, or that you closed the box or said no.

## Active tab

Claude works on the shown tab of the window that you used last. A call that runs completes on the tab where it started, also if you change the tab. The next call goes to the tab that is shown then. Each answer starts with the name of its design.

- `open_design` opens a new tab. If a tab has the file already, Drydock shows that tab and brings its window to the front. This is also true for a recovery copy that a different tab holds. That window is then the one used last.
- `new_design` makes a new tab.
- If the window has no tab, `new_design` and `open_design` make one there. `open_design` refuses a file outside the project folder of the window. Each other tool answers that no design is open. Claude does not go to a different window.
- If you close a tab while a call waits on it, the call gets the answer that the tab closed.
- A question for a tab that is not shown, for example Save As or the box of `request_file_access`, first shows that tab. The approval of links for reference pictures does not do this. It puts a dot on the tab, until you answer.

## Connect Claude Code to the app

Claude Code can work on the design in the Drydock window that you used last. Claude Code sees your selection and your current view. Its edits go into the same undo history as your edits.

This connection is off until you select Help › Connect AI Assistant…. This command turns the connection on. Drydock keeps this setting for the next start. A small dialog box shows "Claude Code can connect to Drydock now." and the next step.

**Claude pane:** this is the quickest way, if you have Claude Code. Press Ctrl+` in Drydock, and Claude runs in the same window. You do not have to install or copy anything else. Refer to [Claude pane](claude-pane.md). The other ways are for the Claude desktop app and for a terminal of your own.

All the connection methods run the same small launcher. The launcher comes with the app. All the connection methods give the server the name `drydock`.

**Claude desktop app on Windows:** the dialog box tells you to install the Drydock extension one time. To install the extension:

1. In the Claude app, select Settings › Extensions › Advanced settings › Install Extension…. In newer versions, select Settings › Desktop app › Extensions › Manage.
2. Select the file `Drydock.mcpb`. The **Show Extension File** button shows this file in its folder. You can also drag the file into the Claude window.
3. Quit the Claude app. Also quit it from the tray icon.
4. Open the Claude app again. The Claude app then loads the extension.

The desktop app runs the extension with its own Node. Thus the extension works with a packaged Drydock and with a Drydock built from a checkout. The build puts the file in `packages/app/dist/mcpb`. `dist:win` copies the file to `packages/app/release`, next to the Windows packages.

**Linux:** there is no official Claude desktop app. Thus the dialog box gives the command for Claude Code in a terminal, with a Copy command button. The command is a `claude mcp add` command. To connect:

1. Select Copy command.
2. Run the command one time in a terminal.

**Connection test:** open your ship in Drydock and ask Claude: "What design is open in Drydock?" Claude gives the name of your ship.

**Other ways to connect…** is a button in the dialog box. It shows the `claude mcp add` command again, with Copy command. It also shows the universal `drydock` MCP JSON entry (with `NODE_OPTIONS` cleared for Antigravity compatibility), with Copy MCP JSON. To use the entry:

1. Select Copy MCP JSON.
2. Put the entry inside the `mcpServers` object of Claude's `.mcp.json` or Antigravity's MCP config file.
3. If the file does not exist yet, save the entry as the full file.

The entry contains the paths of this installation. If you move Drydock, copy the entry again.

**Google Antigravity:** select **Install Antigravity Plugin** (or **Update Antigravity Plugin** / **Remove Antigravity Plugin**) in **Help › Connect AI Assistant…** or **Edit › Preferences… › AI Assistant**. This writes a toggleable plugin directory at `~/.gemini/config/plugins/drydock/` (manifest, MCP config, logo, plus `server/` on Linux AppImages) and never modifies `~/.gemini/config/config.json`. On packaged builds it runs the launcher using Drydock's own executable with `ELECTRON_RUN_AS_NODE: "1"` and `NODE_OPTIONS: ""`.

Which server to use:

- While Drydock is open, use this server, `drydock`. Then Claude works on the design in the Drydock window.
- The standalone server, `drydock-files`, works on design files without the app. Refer to [Standalone server](#standalone-server).

The two servers have different names. Thus you can add the two servers, and one server does not hide the other. But give each session only the server that it needs, because the two servers have the same tools. Do not add the two servers to one Claude Code session.

The launcher starts if Drydock runs or not. The launcher continues to run for all of the Claude session. While Drydock is closed, or while the connection is off, Claude can still see the tools. Then each call tells Claude to start Drydock and turn on the connection. After you do this, the next call works. You do not have to reconnect in Claude Code.

### Start Drydock from Claude

Claude can also open Drydock with the `start_drydock` tool of the launcher. This tool works only after you start Drydock manually on this computer. Each manual start keeps a record in your settings folder. The record contains the location of the app. It also contains a fingerprint (SHA-256) of each file that holds code of the app:

- The program file.
- `resources/app.asar`. From a checkout, `dist/main/main.js`.
- The two worker scripts, the `.wasm` file of the script sandbox and the `.wasm` file of the core, next to the file in the previous item.

The tool starts the recorded app, never a path from Claude. Then the tool waits for the app to connect. If one of these files changed after the record, also because of an update, the tool does not start the app. The tool starts the app again only after you start Drydock manually one more time. From a checkout, the tool starts Electron with the current build of the checkout. Thus, after a new build, start Drydock manually one time.

The build of Drydock writes fingerprints of the worker files and the two `.wasm` files into Drydock. When Drydock starts, it compares the files with these fingerprints. Drydock does not run if one of them changed.

### Turn off the connection

To turn off the connection, do one of these steps:

- In the same dialog box, select Turn off.
- Clear **Claude Code connection** in Edit › Preferences….

While the connection is off, nothing listens.

### Connection security

Only your own account on this computer can connect. The app listens on a local socket (a named pipe on Windows), not on a network port. A client must first prove that it has a token. The token is in your settings folder.

The token itself never goes across the connection. The launcher sends a new random value with an HMAC keyed by the token. The app answers with its own HMAC, under a different label, over that value and a new value of its own. If a program takes the name of the pipe after a crash, it cannot make that answer from the data that the launcher sent. The launcher also skips an endpoint if the app process of that endpoint has stopped.

## Standalone server

Which server to use:

- For design files without the app, use this standalone server, `drydock-files`.
- While Drydock is open, use the server of the app, `drydock`. Then Claude works on the design in the Drydock window. To connect it, select Help › Connect AI Assistant…. Refer to [Connect Claude Code](#connect-claude-code-to-the-app).

The two servers have different names. Thus you can add the two servers, and one server does not hide the other. But give each session only the server that it needs, because the two servers have the same tools.

The server is in `packages/mcp`. Its source files are TypeScript, and tsx runs them. Thus the server works from a checkout, after `npm install`. At this time, there is no built package for the server.

To add the server to Claude Code:

1. Run this command. Use the full path to your checkout.

```bash
claude mcp add drydock-files -- node <path to checkout>/packages/mcp/bin/drydock-mcp.mjs --root <your ship project folder>
```

The server runs the tools in its own Node process. The design is in the memory of the core, which has a limit of 4 GB on each computer. You cannot make this limit larger: the option `--max-old-space-size` of Node changes only the memory of JavaScript. When a design takes 3.5 GB of the memory, the core refuses an edit that makes the design larger, and the design does not change. A model file that needs too much memory is also refused.
The import of a model takes 0.6 to 0.9 KB of memory for each triangle at its height. It takes the most when the triangles do not share their corners. In a test on 2026-12-22, a model with 3,600,000 triangles went in. Before it builds anything, Drydock counts the triangles and compares them with the memory that is left, at 1,000 bytes for each triangle. If they do not fit, it refuses the file and tells you how many triangles it can build in one import. Then decrease the number of triangles, or import the model in pieces.

To add the server to Claude Desktop:

1. Put this text in `claude_desktop_config.json`:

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

To run the same server from the checkout:

1. Run `npm start -w @drydock-soh/mcp -- --root <full path to folder>`. Use a full path in this command. npm runs the server from `packages/mcp`, thus npm looks for a relative folder in that package.
2. Start the `start-guided-session` prompt in your client.

The server options:

- `--root <folder>` is necessary. Drydock reads and writes designs, meshes and images only in that folder.
- `--allow <file>` opens one file outside the folder. It opens only that file, and no other file next to it. For a design (`.SoH`), it also opens the file in which an earlier Drydock kept the companion. This file has the same name, with `.drydock.json` in place of `.SoH`. If it is a link, the option does not open it. To open more files, repeat the option. Use this option to give a reference image or a design from a different location, without a copy into the folder.
- Only the person who starts the server sets these options, on the command line or in the configuration of the client. Drydock refuses a path outside the folder, with a message that tells you this.

### Save over a changed file

The standalone server keeps a hash of the design file when it opens or saves the design. Before `save_design` writes over that file, it reads the file again. If a different program changed the file, `save_design` refuses, writes nothing, and tells you. To write over the changes, call it again with `replace_changed: true`, or give a different path. If the file cannot be read, for example when a different program locks it, `save_design` also refuses and gives the reason. A file that is not there is not a change: the save writes it again. In the app, Drydock asks you in the tab instead.

The design can have more than one file of its own: the file it was opened from, and each file it was saved to since then. `save_design` writes over these files without a question, if no other program changed them. It treats every other file that is already there as a changed file.

With `copy: true`, `save_design` writes a copy to the path. The design keeps its own file, and its changes stay unsaved.

In the app, each box that a tool of Claude opens starts with the line "Claude is asking". If you do not answer in 20 seconds, Drydock tells Claude which question waits. The save continues when you answer.

If Drydock cannot get the notes of the ship ready (names, rooms, paint layers, joined faces, prop links), `save_design` writes nothing and gives the reason. Claude must then tell you what the file would not have. If you agree, Claude calls it again with `without_notes: true`, and the ship is saved without its notes. The open design keeps them and has unsaved changes. Drydock keeps a copy on this PC of the notes that were in the file. A save over notes that the open design does not come from also keeps such a copy first. If Drydock cannot make the copy, `save_design` refuses and writes nothing. In the app, Claude uses the same argument, and Drydock does not show its question.

`save_design` also writes the hull volume measured now into the file. This makes no undo step. It refuses a path that ends in `.final.SoH`, because only `finalize_design` writes final copies.

### File access during a session

Claude can also ask for access to a file during a session, with the `request_file_access` tool. Drydock then shows a confirmation prompt in your client. The prompt shows the full path of the file and the reason from Claude.

- If you accept, the tools can read and write that one file until the server stops. For a design, the tools can also use the `.drydock.json` file of an earlier Drydock, if it is not a link.
- If you decline, close the prompt, or do not answer it in 10 minutes, the file stays closed. Drydock does not ask about that file again until the server starts again.
- After three refusals, Drydock does not ask about any file.

Drydock shows only one prompt at a time. Until the server starts again, Drydock shows a maximum of 10 prompts in total. If the path goes through a link to a different location, Drydock does not open the file, also after a yes. The reason is that the prompt did not show the location of the link target. Claude can ask, but Claude cannot answer the prompt for you.

The prompt protects you only if your client shows it. If a client or a hook accepts prompts automatically, it also gives access to these files. Drydock refuses network paths and folders before it asks you. The prompt needs a client with support for MCP elicitation. If the client does not have this support, Drydock refuses the request. Then use `--allow` to open the file.

### Paths on Windows

On Windows, be careful with paths.

To add the server in PowerShell:

1. Put quotes around each path with a space.
2. Keep the `--` before the node command.
3. Run the command. For example:

  ```powershell
  claude mcp add drydock-files -- node "D:\Drydock\drydock checkout\packages\mcp\bin\drydock-mcp.mjs" --root "D:\Drydock\my-ship"
  ```

To write the paths in the Claude Desktop JSON:

1. Write each backslash two times. One backslash starts an escape in JSON. Forward slashes also work.
2. Do not put more quotes around a path with spaces. Each path is already one string. For example:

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

If a job needs many tool calls, Claude can run a short JavaScript program on the design with `run_script`. The program runs in a QuickJS sandbox, compiled to WebAssembly. The sandbox has no access to the file system, the network or processes. The program gets to the design only through the curated `api`. `tool_help` with the name `run_script` lists its functions and tables. All the edits of the program are one undo step. If the script throws an error or gets to a limit, the design and its undo history do not change.

A script can be kept in a file in the project folder. Thus Claude can change one number and run it again, and it does not send the whole script:

- `file` names the script, in place of `code`. Drydock reads the file. The script cannot read files.
- `values` gives plain data that the script reads as `values`, for example `{ "length": 120 }`.
- `helpers` names files that run first. The script can use their functions.

An error names the file and the line in it. A file has a maximum size of 1 MB, and one run takes a maximum of 16 helper files.

An edit in a script gives back the numbers of the parts that it made: `const { id } = api.addShape(shape)`. If it made several parts, `made` has all their numbers. `gone` has the numbers of the parts that it took away. In `apply_edits`, `as` gives a name to the parts that an edit makes, and `"$name"` is their number in the arguments of the later edits: `{ "op": "addShape", "args": [...], "as": "pod" }`, then `{ "op": "joinParts", "args": [4, ["$pod"]] }`. If the edit made several parts, `"$pod.1"` is the first one, and `"$pod"` in a list is all of them.

A new part gets the lowest free number. This can be the number of a part that an earlier edit took away. The answer gives the number of each part that the step made, changed or took away, and it tells you when a number was given out again.

A script names a part with `api.setPartName(id, name)`, and `apply_edits` with the edit `setPartName`. If a script gives a name that a part cannot have, the answer tells you this, and the other work of the script stays. `api.listParts(design)` lists the parts. A script finds a part by its name with `api.partsNamed(design, name)`. The number of a part can change when a ship is built again, but the name stays with a part that `replace` changes. An answer that tells of new parts gives the name of each named part with its number.

A tool that makes one edit has a function of the same name in scripts, for example `unite_parts` and `api.uniteParts(id, with)`. `tool_help` tells how a script calls a tool's function if its arguments are different, and it also takes the names of script functions. Some functions cannot work in a script, for example `api.makeProp`. The answer then names the tool to use, and the other work of the script stays.

While a script runs, `design` includes the data in the companion: names, links, live symmetry, overlay settings, textures, layers and placed props. Thus the script reads and measures the result that it will make. `api.applyEdit` and `api.applyEdits` also use this data, and the design that they give keeps its own copy of it. Other designs from the api have no companion data. `api.stationSets` and the other functions that can take the companion get it if you do not give one.

The script reads the design when it gives `design` to an api function. The edits after one read and before the next read are a group. The host builds a group one time: at the next read, or at the end of the script. Then live symmetry and linked copies follow all the edits of the group. The undo step uses the same groups. If the script calls `api.editWithSymmetry` itself, automatic live symmetry is off for that group of edits. Drydock rebuilds only the parts that the call names. Linked copies still follow.

A face number in a script is the number of a stored face of the part as the script last read it. Stored faces with the same `group` are one face to you. This is also true for parts with live symmetry and for linked copies. An edit that adds, cuts or removes faces can change these numbers. After such an edit, read the part again before you use a number.

If an edit is refused, it gives an error immediately, and the script can continue without that edit. The build of a group can also be refused, for example if live symmetry makes a sliver at the seam. Then the read gives the error, and the host makes no edits of that group. The message tells you which edits they are. The warnings in the answer show the message again.

A read after each edit is slow on a large part with live symmetry, because the host builds the part again each time. If possible, find the faces for many edits with one read.

All the edits of a script are one list. The shape part of each edit uses the companion data from the start of the script. For example, one edit sets an overlay to `never`, and a later edit in the same script moves the hull. The overlay still moves with the hull. A read between the two edits does not change this. To use the new setting, move the hull in a second call. Symmetry planes and linked copies are different. If a symmetry plane moves with its part, or if an edit makes a new linked copy, the edits after the next read use it.

A script can draw an image. It calculates the pixels, and `api.pixelsPng(width, height, pixels, palette)` makes a PNG from them: 1 byte for each pixel is gray, 3 bytes are red, green and blue, and 4 bytes add alpha. With a palette, each pixel is the number of a color. `api.addLayer`, `api.setLayerImage` and `api.applyTexture` take the PNG, so no file is necessary. The guide page `texture-script` shows a full script. `api.drawPicture(picture, opts)` draws a picture from the steps of `draw_picture`, and gives its PNG as `png`. The pictures of one run can have a maximum of 20,971,520 in total, which is the pixels of each picture multiplied by its number of steps. The time for these pictures has its own limit of 10 seconds in total.

A script can run for 1 second and use 64 MB of memory. The time in api functions does not count in this second. It has its own limit of 10 seconds in total. The host also sets these limits on its work:

- One image call draws a maximum of 512 x 512 pixels. A run draws a maximum of 1,048,576 pixels in total.
- One call takes a maximum of 8 MB of bytes. A run takes a maximum of 32 MB. A design that the script gives to an api function does not count here, and its pictures do not count in the limits on PNG images.
- A run keeps a maximum of 16 designs from the api, and a maximum of 128 MB in total.
- The files for a script are paths in the project folder, or files that you allowed with `--allow` or with the approval of a request. Together, these files can be a maximum of 32 MB.

### Rooms in a script

A script can make and change the rooms that Drydock keeps track of. The names of these functions are in `packages/core-rs/src/api/interior.ts`, each with its description.

| Work | Edits | Questions |
|---|---|---|
| Rooms | `makeRoom`, `reshapeRoom`, `setRoom`, `removeRoom`, `moveRooms`, `resizeRoom`, `moveWalls`, `scaleRoom`, `splitRoom`, `mergeRooms`, `pairRooms`, `unpairRooms`, `keepInside`, `adoptRoom`, `fitRoomToWalked`, `pullRoom`, `roomToBody`, `duplicateRooms`, `arrayRooms`, `unlinkRooms` | `roomList`, `proposeRoom`, `roomContents`, `roomPlaced`, `snapPoints`, `paintLost`, `notRecovered`, `gameLoad`, `twinOf`, `roomGrab`, `pullMeans`, `pullMade`, `linkedWith` |
| Hidden parts | `letDrydockKeep`, `setRoomEdge`, `refitWalked`, `layBarrierFloor` | `ownedStates`, `roomEdges`, `voidTroubles`, `fitWalked` |
| Corridors and joints | `addCorridor`, `editCorridor`, `findAnotherWay`, `addRoomLink`, `setRoomLink`, `removeRoomLink`, `closeGap` | `planFollow`, `findWay`, `wallsAt` |
| Lifts, steps and entrances | `addLiftLink`, `setLiftLink`, `addSteps`, `markEntrance`, `unmarkEntrance`, `addEntrance` | `liftDependents`, `entranceDrop`, `bayFit` |
| People | `addUse`, `attachUse`, `berthHere`, `setSolid`, `keepAboard`, `layCrewPaths`, `keepCrewPaths` | `roomUses`, `solidityOf`, `overboard`, `crewSegments`, `pathScore`, `upAt`, `crewReach` |
| Checks | | `interiorProblems`, `unanswered` |

- To name a room, give its key (`room-1`) or the id of one of its parts. `roomList` gives the keys.
- `addRoom`, `editRoom`, `deleteRoom`, `addDoorBetween` and `generateWalkPaths` are older edits. The parts that `addRoom` makes have no record, thus no corridor follows them. `adoptRoom` makes a record for them.
- On a room that Drydock keeps track of, Claude cannot use `editRoom`, `deleteRoom`, `addDoorBetween`, `addWindow` or `addWindscreen`. These edits change the room without its record. The refusal names the edit or the tool to use.
- `checkDesign` does not include the checks of the rooms. `interiorProblems` gives them.

## Blender

Blender is a separate MCP server. Drydock does not start Blender, and does not communicate with Blender. Add a Blender MCP server to the same client, next to the server of Drydock. Then Claude works with the two servers.

Claude builds the hull with the tools of Drydock. If you prefer to model the hull in Blender, export a mesh into the project folder. Then Claude imports the mesh with `import_mesh` and checks it in Drydock. If a step needs Blender, the guide tells you, and it tells you why.

## Guide step routes

This table shows the route of each guide step. The table is generated from the guide, `GUIDE_STEPS` in `packages/core-rs/src/api/tables.ts`. If the table and the guide are different, a test fails.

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

Drydock refuses some work before it builds anything. The message tells which limit applies.

### Shapes and rooms

- Round shapes take 3 to 256 segments. A sphere takes 2 to 128 rings. A torus tube takes 3 to 128 sides. Drydock refuses a count outside the range with "must be a whole number from 3 to 256, got ...".
- A profile for `revolve` can have a maximum of 128 corners. A profile for `extrude` or `loft` can have a maximum of 512 points. The sections of a loft can have a maximum of 8,192 points in total. An `array` can make a maximum of 1,000 copies.
- A room footprint (`addRoom`, `add_room`, `apply_edits`) can have a maximum of 512 points. The message is "a footprint may have at most 512 points, got ...".
- The room void builder accepts a room from a design with a maximum of the same 512 outline corners. The void repair fills holes with a maximum of 512 corners, and a maximum of 4,096 open edges in total.
- In the community samples and the designs of the archive, the rooms with a void to rebuild have a maximum of 12 floor triangles.

### PNG images

- One call can decode a maximum of 67,108,864 pixels (2^26, four 4,096 x 4,096 images) of PNG images. This count includes the sheets that the call draws from these images.
- Drydock measures each PNG from its header before it decodes a PNG. Thus, if a small file decodes to a very large image, Drydock refuses it first: "one call may decode and draw at most 67,108,864 pixels".
- This limit applies to these functions:
  - `planPalette`: the images of the requests, and the sheets that the plan would draw.
  - `markingLayer` and `bakeAtlas`: the marks, the material image and the sheet.
  - `fitToReference` and `compare_with_reference`: the drawings.
- `plan_textures` and `paint_atlas_sheet` first keep their own count, with the same size (67,108,864), before they give anything to the core. This count includes:
  - The PNG files that they read, as their headers give them.
  - The textures that they generate. The size of each texture comes from its size option (or the default size of the kind). Drydock calculates these sizes before it draws a texture.
- Thus Drydock refuses 100 generated 4,096 px textures, and draws none of them: "would draw 16,777,216 pixels, and with the 67,108,864 already counted in this call that is over".
- Then the core counts again, separately, when `planPalette` or `bakeAtlas` decodes these images and draws its sheets. Thus one call can generate a maximum of 67,108,864 pixels, and the core can count a maximum of 67,108,864 more.
- The size of a lettered texture comes from its text. Thus the count uses the length of the text. The result is equal to or more than the real size.
- A `wallPanels` texture with more height than width can be larger than its estimate. Drydock checks its real size immediately after it draws it. If this texture moved the count over the limit, Drydock refuses the call immediately after this texture.
- Drydock refuses a PNG with more than one IHDR header. Thus the size in the header is the size that Drydock decodes.
- In a script, the PNGs for one api call can have a maximum of 33,554,432 pixels. This applies to all functions, and includes the inputs from `run_script`. The pictures in a design that the script gives do not count. The PNGs of a full run can have a maximum of 67,108,864 pixels. The message is "one call in a script decodes at most 33,554,432".
- The textures that a script generates also count in the 67,108,864 pixels of the run, and in its drawing budget.

### Triangles

- One call, one list of shapes and one script run each have a triangle budget. This budget is a safety limit of Drydock, not a limit of the game. It is ten times what the game can hold.
- The game holds a maximum of 120,000,000 bytes of design memory. Finalize refuses a design from 121,200,000 bytes. Edits never refuse a design for this reason. Their notes tell you when Finalize will refuse the design.
- The smallest number of bytes for a triangle is half of a 235-byte flat quad face. At this size, ten times the limit is 10,212,765 triangles. Thus one call or one list of shapes can build a maximum of 10,212,765 triangles.
- Drydock refuses a list over this limit with "one list of shapes may build at most 10,212,765 triangles, Drydock's safety limit".
- Some builders multiply their input (for example `array` and `loft`). These builders calculate their size first, and refuse before they build.
- A script run can build a maximum of 40,851,060 triangles in total, four times the limit for one call. This count includes what the api builds and what the edits of the script add.
