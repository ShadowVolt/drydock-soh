# Sheets: the decisions every writer shares

A sheet is a stack of layers. Trim strips, texts and displays are layers kept as **recipes** and drawn with the sheet. Marks and panel lines are Decal parts over the hull with a record of how they were made. A wrong signature goes to the controller, not round it. `later!("job 3", ...)` says whose a body is.

## The records (`companion/surface_sheets.rs`, written)
- A layer has `recipe` exactly when its kind is Strips, Text or Screen. In the file the key is `strips`, `text` or `screen`. A recipe that is wrong, or has a key this version doesn't know, makes the stack one kept `as_read`: shown as committed, never edited. An older Drydock does the same with the three kinds.
- `SurfaceEntry::marks` and `lines` are by Decal part, `screen_styles` by name. Write them through `with_mark`, `with_lines`, `with_screen_style`; `with_mark` keeps the two twins naming each other. What couldn't be read stays in the file. Before writing a first record ask `unread_whole(c, key)` and refuse if it gives something: it would be lost.
- **By itself, in every edit:** a deleted part's record goes, and its twin is alone; a part moved whole takes `cap_ft`, `ink_ft`, the points and the mirror plane along; a whole copy (`Made::made_from`) has a record of its own, without twin; a piece of one has none. When the hull moves under a network, its points go by the rule of its strips' corners (`overlay_follow.rs`). An edit of yours adds nothing for this.
- A mirrored copy of a mark keeps its record though its text reads backward: read the handedness from its UVs. After a slanted turn a network has both sides' points and no `mirror`.
- `both_sides()` gives a network's points and lines on both sides of its plane: build from that.
- A strip's picture is a layer file of its own size. `stack_files`, `layer_records` and `rename_layer_files` have it already, and `read_layers` still refuses it (job 1, below). Several strips of one sheet may name one file; no two layers may, so a strips layer can't be copied (`addLayer` with `like` refuses it).
- `SheetFrom::library` is the library's own `id`, not its key in `props.libraries`, which can change.

## What all hold to
- **Fonts** are known by hash, outside the document (`texture/fonts.rs`). A font that isn't given: the sheet stays as committed, an edit of the layer is refused and names the file, and that answer is never kept. `font_files(entry)` lists them, those of stacks kept as read too. On picking, main puts the font in Drydock's own folder by hash; a save writes it to `textures/` with the layers.
- **A recipe is drawn once,** kept by `recipe_key`: colors as what they are, the own style, font hashes, picture stamps, size. While the page makes layers smaller for a drag (`layer-shrink.ts`), a recipe is drawn at full size and shrunk as a picture.
- No recipe reads light, normals or occlusion. Any size, 1 to 2048 a side, each by itself.
- **An edit of a sheet that has a slot commits it in the same step,** its faces too: `steps.rs`. An edit that needs a slot refuses with `SohError::for_room(n)`; the runner then frees room (`make_room.rs`) and runs it again. Never take a slot whose picture no face shows.
- Faces are taken whole (`hull/faces.rs whole_faces`). `strip_layout` reads stored faces: a joined face with a hidden line must come out as one band, never as two stacked halves. New strips and marks are made as one face each.
- `addLayer` and `setLayer` are the exception: like every edit of a layer they leave the sheet to the next commit, which the app and the tools ask for. In both, a field of `text` or `screen` given as null is taken off, or goes back to its default. A layer whose font isn't given is refused every change but one that names another font or style, an own style's font too.
- All edits are `PLAIN`. A new op name is in `op_table.rs`, `core-rs/src/api/{sheets,constants,tables}.ts` and `types/api.ts` already.
- Words: "marks" and "panel lines", never "overlay".

## Who makes what again
| What happened | Then |
|---|---|
| A recipe, own style or design color changed | Its sheets are drawn and committed, in the step |
| Strips changed | Also `relay_faces`: V goes with the strip **by id**, U is scaled about 0 by old over new `repeat_ft`, pins the same; layers above go through `move_stack` |
| Faces on a sheet unwrapped anew | A text or display whose box meets a moved island becomes a picture, with a note; the others stay |
| The hull under a mark or line changed | Follow moves corners and points. Nothing is built anew until it is edited |
| A mark is edited | Its place is the plane fitted through its faces' UVs, and the same fit says whether it is flat still. Its twin follows |
| A network is edited | All strips anew from the points, on the hull as it is. Another number of faces than `faces`: refused, unless `rebuild` |
| Update Props, `stack_stamp` equals `from.stamp` | Replaced in place, same slot; the props' faces take the library's UVs, others `relay_faces` |
| Update Props, changed on both sides | Both kept, the library's on another slot; with none, that prop stays as it is, with a note |

## The layout of a trim sheet (job 2), worked by hand
`d` px a foot. A strip has `h = max(8, up8(round(height_ft * d)))` rows, with 8 rows of its own edge above and below. If the sum of `h + 16` passes 2048, `d` is lowered until it doesn't, with a note. Width: a strip's **spacing** is its pattern's, else its picture's width. Auto: `W = min(2048, up8(largest spacing * d))`, 8 without any; a strip takes `n = max(1, floor(W / (spacing * d)))` repeats and `repeat_ft = n * spacing`; a flat strip's `repeat_ft` is its height. A given width: `W = round(width_ft * d)`, `n = max(1, round(width_ft / spacing))`. A strip with both keeps the pattern's spacing exactly, and its picture is laid the whole number of times that comes nearest. A strip's V runs from `1 - (y + h) / H` to `1 - y / H`.

1. **Five strips,** 1, 0.5, 2, 0.25 and 0.1 ft at 32, nothing repeating: h 32, 16, 64, 8, 8; y 8, 56, 88, 168, 192. Sheet 8 x 208.
2. **Patterns every 0.25 and 0.4 ft** at 32: W = up8(12.8) = 16. The first has 2 repeats, `repeat_ft` 0.5; the second 1, 0.4.
3. **22 strips of 3 ft** at 32 need 22 x 112 = 2464 rows. Each may have 93, so h is 72, d just under 24.17, the sheet 1936 high.
4. **Width 4 ft** at 32, holes every 0.3 ft: W 128, 13 repeats, `repeat_ft` 3.9; a flat strip 4.

Any layer above the strips, or a `pictures` strip, sets an auto width to 4 times the tallest strip first, or 8 px would repeat over the wall.

## Who writes what
| Job | Files |
|---|---|
| 1 recipes, displays, colors | `sheets/{draw, new_sheet, render_texture}.rs`, `texture/colors.rs`, `texture/paint/*`, `texture/screens/*` |
| 2 strips, mirror twin | `sheets/{trim, map_strip}.rs`, `build/mirror_twin.rs`, `texture/strip_uv.rs` |
| 3 marks, decals, lenses | `build/{marks, lens}.rs`, `texture/{overlay_parts, decal}.rs` |
| 4 panel lines | `build/panel_lines.rs`, Pack's note on bars |
| 5 fonts, sheets with props | `texture/fonts.rs`, `build/{carry_stacks, pictures, prop_update, place_props, paste}.rs`, the hosts |
| 6, 7 the app; 8 Claude's tools and docs | as in the plan |

**The questions** (`api/sheets.rs`, types and names in `core-rs/src/api/sheets.ts`): arguments and answers cross already, and each goes to one function whose body is still to be written. A refusal gets the question's name in front.

| Question | Function | Job |
|---|---|---|
| `shipOutline(design, view)` | `new_sheet::ship_outline` | 1 |
| `layerStamp(companion, texture, layer)` | `paint/stamp.rs layer_stamp` | 1 |
| `renderTexture(design, companion, texture, { as?, layers? })`, a PNG | `render_texture::render_texture` | 1 |
| `markSpot`, `flatAreas` `(design, companion, mark)` | `marks::mark_spot`, `flat_areas` | 3 |
| `previewPanelLines(design, companion, lines, opts?)` | `panel_lines::preview_panel_lines` | 4 |
| op `files.ownFont { sha256, bytes }` | `fonts::give_own_font` | 5 |
| `fontFiles(companion)` | `surface_sheets::font_files` | written |

`sheets/given.rs` reads a mark, lines and their look, for the questions and for the edits of jobs 3 and 4 alike.

**Where a kind is asked for (job 1):** `paint/flatten.rs` `files_of` (strips' pictures load, but are not held to the stack's size), `color_names_in`, `layer_trouble` (a new kind `recipe`), the drawer round line 970, `laid`; `paint/stamp.rs stamp_of` and `warm_stamps`; `paint/files.rs read_one` (a strip's picture has its own size); `paint/relay.rs` (`baked_recipes`, to be called in `keep_stack_look` and `layered_sheet`); `paint/stack.rs` `ResizeStack`, whose boxes must be scaled with the sheet, and `move_stack`. `addLayer` and `setLayer` take texts and displays already, but both end in `draw::check_recipe`, so they refuse by its name until that is written. A recipe layer in a file draws nothing until then.

**Pictures of the game's own library (jobs 1, 2 and 5):** a sheet with pixels from one carries `SurfaceTexture.game`, and the ship the license's notice (`companion/game_textures.rs`, which comes with the join of next/all). A strip's picture taken from a library texture marks its sheet by that file's function, and the mark goes along when sheets travel with props.

## Deferred before, due now
- **Job 1:** displays at 256 x 2048, 300 x 700, 1 x 1. A resize that makes a display smaller than 48 px names the display. The refusal of a long text gives a wrong height past some 1,000 characters, and says "doesn't fit" for other faults too. A large schematic is filled at more than 1024 px, or its curves step. An outline nearly on one line is dropped by its area (under about 1 px²), and `read_ship_outline` refuses by the same rule. The capture gives one merged outline, even-odd, to three decimals or more, and only a schematic takes one.
- **Job 6:** the default names of new displays. A style kept as read is listed as such.
- **Testing phase:** undo compares the companion; an unknown key in a recipe locks the stack.

## Where the plan was wrong, or is done otherwise
| Plan | Here, and why |
|---|---|
| `move_stack` gives the entry | The entry and notes: a text or display that lay in no box keeps its place, moved inside the new sheet where it has to be, and a note names it |
| `MarkSpot.faces` as `FaceRef`s | `UvSelection`s, as Show room gives them |
| `StripPicture { texture, width_ft }` | `{ file, sha256, width_ft }`: a texture's source is only with the host, and a recipe has to draw from the entry alone. `setTrimSheet` takes a texture's id and copies its pixels |
| `twin` names the original | Each names the other, or an edit of the copy couldn't bring the first along |
| A network moved off its mirror | It gets both sides' points; else the next edit would lose a side |
| `ScreenStyle` for an own style | `StyleOrName::Style` becomes an `Arc<dyn ScreenStyle>` |
| `steps.rs` on `Work` | On the runner itself, so each step has all that an edit has |

## A finished picture as a trim sheet
The strips are marked on the picture and the picture is never changed. A drawn sheet and a picture differ only in where the strips come from: `bands.rs` gives both in one form, and every map, snap and question takes that. Users read "strip" (the whole width, repeating) and "piece" (a box, laid once).

- **The record** is `SurfaceTexture::trim` (`companion/surface_trim.rs`): strips and pieces by id, in px of the `size` beside them, and the px a foot where known. Only shares of the picture count, so a slot may hold it smaller. A key this version doesn't know leaves the whole record as read, and an edit refuses. Where a stack has a strips recipe, that goes first.
- **One edit sets them all,** `setTrimBands`; None takes them off. Marked, a texture counts as one that repeats, so Pack gives it a slot of its own. Made a Picture again, it loses them, with a note. Strips never overlap each other, nor pieces each other; a piece may lie on a strip.
- **No face moves when a strip's edge does.** `trimOf` counts the faces on each, by their middle, and those that reach past it (`off`). `refitStrip` lays them again.
- **Another picture** of the same shape keeps the record as it is; one of another shape keeps each strip's share of it, with a note, so the faces still lie on their strips.
- **It goes along** with the texture: copy, paste, props, library, layers and a palette packed again. A new sheet made by the atlas is another texture and has none.
- **Laying** (`Lay`). Proportions: one size both ways, so a square on the strip is a square on the hull. It is what the page sends and what `mapToBest` does. Fit: stretched over each face's height, along as large as it is in feet; it stays what `mapToStrip` does when nothing is given, for old calls, and is a choice for flat colors and lines. A picture whose px a foot aren't known takes it as Proportions. True: as large as it is. Like: at the px a foot that `placement_of` reads from another face's UVs, level with it. A piece is laid once on each flat group of faces that hang together, and its UVs never leave it.
- **One size a run** (`evenly`). Each face lies straight along its lower or its upper side, whichever is longer over the run, so a row round a cone doesn't drift. Where the heights along the run differ by up to 15% (`MOST_CHANGE`), the strip follows both sides and has the size of the mean height by area. Past it the size is that of the highest face, the strip goes straight, and lower faces and tapering ones show less of it. Where no face reaches past the highest one, all lie at its level, so a wall runs on over an opening. Rows beside rows are laid run by run, as for the best strips, each at its own size. `Taper` decides by hand, but a face with a hole or a step in it, such as a wall of one face with a doorway, always lies straight: its lintel is no side to follow. What a cone leaves open at shared edges is closed at the middle, up to 15% of the height.
- **One panel by itself** takes the strip its long way, so a post has it running up. A wall panel whose height is clearly nearer to the strip's than its width takes it level instead, however narrow it is. So does one that is about square (less than 1.25 times as high as wide).
- **A flat place in pieces** (`flat_place`): faces in one plane that hang together, of which more than 30% of the area is in faces with no height of their own (one that changes by more than half along them), are laid as one face at one level. A wall in wedges round an arch is this. For the best strips it may be stretched half as much again as a run; where no strip fits even so, its faces go by themselves.
- **Corners of a frame** (`strip_uv.rs carried`): at an edge oblique to the strip, where the next face has two sides that run the turned way, the strip turns with them. U runs on at the middle of the miter, and the strip's top is outward all the way round. `stripUV` doesn't do this.
- **True size** on taller faces is refused with both heights; with `cut` the knife (`build/hull/knife.rs`) parts them into rows as high as the strip, from their lower side. Each row keeps the way along that its face had, as rows one above another would run up by themselves. A part with states isn't cut.
- **The edge.** A drawn strip has 8 rows of its own round it. A finished picture has none, so UVs stay half a texel inside the strip. That keeps the neighbor out at full size only: the smaller pictures that the graphics card makes for a far view mix neighboring rows, and no UV can undo that. The remedy is in the picture, with strips a few px higher than what they show.
- **A run** (`best.rs`): from a face on past each edge that stands across the strip, as long as the next face is about as high, over corners, bevels and parts. In one plane a lower face goes along with a higher one: the wall over and under an opening. An upright face runs level. One that would be alone so and is longer the other way runs that way.
- **The best strip** for a run: the one whose size has to change least, either way (a strip by its height, a piece by both sides, and pieces go only to flat runs). None within the factor given (1.5): the run stays and is told of, as it wants a texture that repeats. Faces of a station that show the game's own picture are left, like textured ones.
- **Proposed strips** (`propose.rs`): a strip ends at a row where faces begin or end and hardly any area (10% of the emptier side's) lies over. So halves and thirds of a strip, and faces that show a part of it, are one strip with it. Where more than half of the borders have a row that no face shows, the strips stand apart, and those that touch are one too; where they all touch, they stay as found. A band of rows is pieces and no strip when no island in it (`face_islands.rs`: faces joined on the ship and on the picture) begins at the picture's left side, ends at its right one or runs past; islands that one covers by more than half are one piece. The px a foot are those that most of the area has, sizes within 10% as one; a door's faces count once, whatever its states. `a_real_ships_sheet_gives_its_strips` holds three sheets of a real ship to the 22 strips, the 6 strips and 25 pieces, and the 27 pieces they were made with. `proposeTrim` gives pieces only beside strips; without a strip it reads the picture's colors.
- **Equals.** Strips that fit about as well are equal: the first attempt takes the one a neighbor has, else the one that a run of the same height took (walls, floors and ceilings apart), so that the rows of a floor look alike. Each next attempt takes the next in an order drawn for that run, so the same number always gives the same.

## What the strips are used for
`trimUse(design, companion, texture)` (`trim_use.rs`) measures a texture's strips and pieces on the ship, for a page that asks once for a design and a texture. The palette report's areas and counts and the areas of `faceTextures` go by the same rules.

- **Which strips.** Those of the notes; else the guess above, kept until a part that shows the texture is another (`guess_kept`). Three found strips (`SHEET_STRIPS`) make a trim sheet. With none and two pieces or more it is a picture whose pieces are named; with anything else found, a picture. A texture that shares its slot has no strips here and says why, and its faces are those in its rectangle. `size` is the slot's picture; a texture on no slot, as a new display is, has that of its layers, and 1 x 1 where it has none.
- **Which faces.** Those a finished ship shows: not those of walked spaces, barriers and jigs, nor the slot-0 faces of a screen with a picture of the game's own. A door's, landing gear's or lift's faces are one set in many positions, and one position counts (`counted_state`): a door's closed one when it stores one, a lift's car, else the stored one. A turret's base, gun and screen are different faces, and all that are drawn count. The rows name every state's faces; the edges are those of the states the view draws. Lifts are measured where the ship has them.
- **On a strip** is a face that `stripsOfFaces` puts there: all of it, or 75% of its rows.
- **Kinds,** by a face's own triangles, as its stored normals may point anywhere: down within 45 degrees is a ceiling, upright within 30 a wall, between them a slope. Up within 45 it is a floor when `height_above_floor`, asked 1.5 ft over the middle of its largest triangle in the landed state, gives more than 0 and less than 2.25 ft; else a flat top. Before that come a door's faces, and those of a part whose box is between 0.15 and 1.5 m high, under 2.2 m on its longer side and over 0.25 m on its shorter: furniture.
- **High or wide.** How far faces reach across a strip is a width where more than half of the area faces up or down within 45 degrees (`flat`), whatever it is of. A table is furniture by its box, and the strip across its top reaches along it: 1.72 m on one that is 0.74 m high.
- **Rooms,** by part: its room in the notes; its group name when a walked part has the same; where it stands (`interior/part_places.rs`); its group name; its type's name. The builder's names go before the place, which puts the walls between two rooms under either. A door is in none.
- **Laid,** by triangle and area: even when the sizes along and across differ by at most 8%, true size when both are within 8% of the strip's own as well. The own size is the strip's, not the sheet's px a foot: a drawn strip with a pattern may have another along than across. Without a known scale nothing is at true size.
- **Unused rows** are runs of 60 rows and more on a picture 2048 high, in proportion on others and never under 4, repeats counted in. The 8 rows round a drawn strip are its edge and not free.
