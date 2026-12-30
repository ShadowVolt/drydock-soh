# Texturing

This page walks through the complete procedure for texturing a ship or object in Drydock. It serves both manual builders and AI assistants: `get_guide` returns the guide index, and calling `get_guide` with a step's id below returns that individual page.

These steps explain how to execute a texture pass, not what style your ship must use — you choose the look in step 1. Game rendering rules come directly from the OpenShores source code. For app panels and buttons, see [Textures](guide/textures.md). For MCP tool details, see [Claude tools](claude-tools.md#textures-and-layers).

## Preparation

Finish the geometry first. Changing the shape after painting forces you to redo your textures.

Follow steps 1 through 8 in order — each step builds directly on the one before it.

## 1. Write the brief

Guide id: `texture-brief`.

Write a short brief before touching a color:

1. Every material and which parts or faces receive it.
2. What separates adjacent materials: color, color variation, pattern scale, or shine. Neighbors with no contrast blur into a single material.
3. The one or two focal areas meant to draw the eye, plus the large calm areas that balance them.
4. Surface condition: new, kept, worn, or neglected — and the cause (hands, feet, weather, heat, cargo).
5. The closest distance, in feet, where players normally view the object, plus its lighting (exterior, enclosed room, or sunlit room).
6. Any readable text, plus which faces carry empire colors.

Sample colors from multiple reference images. Remember that a photograph shows surface color multiplied by that scene's lighting. Describe concrete visuals ("dark blue-gray with fine lengthwise streaks") instead of bare material names ("metal").

If you have no references yet and are working with an assistant, it should ask what each part is made of, whether it is new or worn (and who uses it), what viewers should notice first, whether it is plain or busy, and where players stand. Rather than guessing a style, it should present two or three flat-color options on the model so you can choose.

## 2. Block in the color

Guide id: `face-colour`.

Assign flat base colors to faces first. Face paint requires no UVs and updates in a single step, making it the fastest way to lock palette balance, separate neighboring materials, and check focal contrast.

Inspect at the distance from your brief and much farther away. If two neighboring materials merge from a distance, adjust brightness so one is lighter or darker — value contrast survives distance; hue-only contrast vanishes.

Flat paint is not the finished surface. Base color is only one of the five properties that define a material (see step 5). Stopping here leaves every material looking like smooth plastic.

Face paint also carries an alpha value that controls how strongly it covers an underlying texture. Once you apply a texture to a face, clear its paint or reduce alpha to a light tint.

## 3. Carriers

Guide id: `texture-carriers`.

Every design is capped at **15 texture slots**, **120,000,000 bytes** of uncompressed memory, and **14,000,000 bytes** compressed. Each image costs its pixel count multiplied by its bit depth:

| Depth | Bytes per pixel | 1024 x 1024 | 2048 x 2048 |
|---|---|---|---|
| 1 bit (two colors) | 1/8 | 131,072 | 524,288 |
| Indexed (256 colors, default) | 1 | 1,048,576 | 4,194,304 |
| Full color | 4 | 4,194,304 | 16,777,216 |

Each side can range from 1 to 2048 pixels in any aspect ratio. Long, narrow objects pair best with long, narrow images.

Use available slots — leaving slots empty offers no bonus. Spend a slot whenever it separates adjacent materials at the distance in your brief and no cheaper carrier can do the job.

| Carrier | Best for | Cost | Poor fit for |
|---|---|---|---|
| Geometry | Parts that change the silhouette or catch light at the brief distance | Triangles (~200 bytes each) | Fine surface patterns |
| Face paint | Block-in, tiny faces, light tints over textures | Nearly zero | Variation, grain, joins, wear |
| Repeating texture (`draw_picture` creates one) | Large surfaces or fine grain | 1 slot + small image | Unique, one-off marks |
| Shared sheet | Packing many small images together | 1 slot for the group | Seamless tiling |
| Trim sheet | Long materials, borders, frames, and rails laid continuously along strips | 1 slot for all strips | Unique, one-off marks |
| Marks and decals | Names, numbers, emblems, and labels | 1/8 byte per pixel for text; many share 1 slot | Large areas |
| Panel lines | Lines too fine for a texture sheet (thin strips floating just off the hull) | Triangles; all lines share 1 slot | Filled color regions |
| Displays | Lit panels with text (drawn displays) | Portion of 1 shared slot | Live telemetry—use game displays, or mod displays via **Surface › Detailing › Marks and panel lines › Make Mod Display** and **Interior › Furnish › Mods** (for dynamic mod lights, use **Make Mod Light** on the **Surface › Detailing** tool shelf) |
| Painted sheet per object | Localized wear, whole-object variation, custom marks | 1 slot + highest memory | Fine grain (pixels spread over every face) |
| Finish and glow | Lighting response (step 7) | Zero bytes | Patterns |

Most objects mix two or three carriers. Write out a plan table listing material, carrier, slot, image dimensions, bit depth, and bytes, then compare totals against `palette_report` and `memory_breakdown`.

Step 6 covers trim sheets, marks, displays, and panel lines in detail.

## 4. UVs and density

Guide id: `texture-uvs`.

Texel density measures texels per foot. Target roughly one texel per screen pixel at the distance in your brief. For a 1080-pixel-tall display:

**texels per foot = 1158 / distance in feet**

That yields 232 texels/ft at 5 ft, 58 at 20 ft, and 23 at 50 ft. Pick one target density and hold it consistently across the model. Viewers rarely notice slightly low density, but mismatched densities sitting side by side stand out immediately. Keep adjacent faces within 25% of the same value.

- **Repeating textures:** Density equals image width (in pixels) divided by one repeat's width (in feet).
- **Trim sheets:** Map faces directly to a strip so strip height spans face height and runs cleanly from part to part — no manual UV math needed. On already-unwrapped geometry, use **Snap to strip**. You can also mark strips on an existing image and use it the same way.
- **Painted sheets:** **Unwrap for Painting** assigns unique texels to every visible face on a new sheet, and allocates just 1 texel to faces hidden from outside.
- **Seams:** Place seams along sharp edges, material transitions, or hidden sides. A seam running across a smooth face breaks grain flow.
- **Mirrored geometry:** Mirrored sides share texels by default to halve memory, which mirrors text and duplicates stains. Turn on **Own texels** to separate them, or use **Mirror Copy** for a copy whose text reads properly on both sides.
- **Rotated islands:** Packing can rotate UV islands by 90 degrees, sending directional grain two different ways across the ship. Disable rotation before painting.
- **Non-square images:** Drydock treats repeat size as the image's width and scales height from the aspect ratio. Only **By Facing** keeps height equal to width (matching OpenShores).

Run `uv_islands` to inspect minimum, median, and maximum density plus stretch; it returns up to 20 islands starting with the worst outliers. Toggle the checker view to spot UV distortion visually.

## 5. Make the picture

Guide ids: `texture-picture` and `texture-script`.

Write one line for each of the five material properties before painting:

1. **Base** — flat color in even light.
2. **Variation** — broad color shift spanning several feet.
3. **Grain** — smallest surface pattern, with size in inches and direction.
4. **Joins** — how pieces meet (gaps, seams, fasteners) and their spacing.
5. **Wear** — visible marks and their physical cause.

If two materials share all five lines, they will look identical — change at least one line.

Build in layers from large shapes down to fine detail: base, variation, joins, grain, wear, and marks — one layer per pass. Check the render at the brief distance after every layer. If a new layer makes no visible difference, delete it and stop.

- **Base:** Fill layer per material, masked to its faces.
- **Variation and joins:** `draw_picture` builds an image from steps (noise, lines, threads, shapes). Supply the sheet's density so all sizes stay in inches, and output straight to a new layer. For broad variation, apply gray noise in Overlay blend mode at low opacity.
- **Grain:** Compute grain size in texels as `(inches x density) / 12`. Below 2 texels, the painted sheet cannot hold that grain — move the material to a repeating texture instead. Calling `draw_picture` with target faces creates that texture automatically; use `repeat` projection so it renders at true physical scale.
- **Preview test:** Calling `draw_picture` with neither a texture nor faces previews the output without modifying your ship.
- **Scripts:** Reach for a script only when step lists fall short (batching across multiple textures, geometry-dependent artwork, or custom per-pixel math). Scripts expose `api.drawPicture`, `api.tileNoise`, and `api.pixelsPng`, feeding PNG bytes straight into a layer or texture without writing temporary files.

**Ground wear in physical causes.** Every mark needs a real-world explanation; delete random grime that has no cause. Procedural layer masks detect wear zones from ship geometry — see [Painted textures](guide/painted-textures.md).

| Cause | Location | Mask rule | Appearance |
|---|---|---|---|
| Rubbing (hands, feet, cargo) | Outer edges, corners, handles, walkways | `outer-edge` | Top coat wears thin, exposing the underlayer |
| Settling (dust, soot, spills) | Inner corners, wall bases, upward-facing surfaces | `inner-corner`, `height`, `facing` up | Distinct settled color with a readable border |
| Running (leaks, rain, exhaust) | Below openings or fasteners | `height` | Streak following gravity or airflow, fading out |
| Heat and sun | Faces turned toward the source | `facing` | Localized color shift |

Add noise to every mask so borders look organic instead of straight lines, and use `faces` to keep wear confined to one material.

Inner-corner masks represent settled dirt or residue — never fake shadow. Do not darken recesses to simulate depth (see step 7). Also note that inner-corner detection only triggers where two parts touch surface-to-surface; where one part passes through another, no corner is detected.

**Lines and text.** Painted strokes narrower than 2 texels break into stair-steps — use panel lines (step 6) instead. Put text on its own editable layer over flat, uninterrupted faces, with capital letters at least 10 texels tall.

**Seamless repeats.** Keep repeating tiles free of unique landmarks and keep internal contrast low. Add macro variation across the hull using low-alpha face paint varied panel by panel. View ten repeats side by side: if you can count tiles at a glance, find the landmark catching your eye and remove it.

## 6. Trim sheets, lettering, displays and lines

Guide id: `texture-sheets`.

Drydock stores the parameters for these generated assets so you can revise words, heights, or colors later and regenerate cleanly. In the app, click **New** above **Textures** on **Surface › Detailing** (**Surface › Materials** has **Add** above **Palette** instead; see [Textures](guide/textures.md)). For MCP tools, see [Sheets, marks and panel lines](claude-tools.md#sheets-marks-and-panel-lines).

**Trim sheets.** Create one strip for each long material, border, and rail.

- Match strip height to the faces using it. Large aspect mismatches squash round holes into ovals; pick a closer strip or preserve proportions.
- Assign a repeating grain image so strips do not read like smooth plastic (Drydock embeds a copy inside the sheet).
- Add join lines. A highlight line represents a lighter chamfer edge, not emitted light.
- Map faces onto strips so they continue seamlessly from part to part. Existing face mappings survive later strip edits.

Each trim sheet supports up to **85 strips**.

**Lettering.** Pick your font intentionally — Drydock includes a plain font and a narrow font, and you can import a custom font file (copied into the `textures` folder; verify its license allows redistribution before sharing).

- On the hull, use a **mark** over a flat, clear surface. If it does not fit, Drydock explains why and reports the maximum fitting height. Marks can also wrap across gentle hull curves.
- Mirror a mark onto the opposite side without flipping the letters.
- For ship, captain, and empire names, use OpenShores name decals so the game fills in live text.
- On a painted sheet, keep text on a dedicated layer.
- On a single object face, place a decal.

**Displays.** Define the display's purpose, audience, and viewing distance first. Supply the real labels — Drydock fills out secondary placeholder text. Base the style on your references; only use LCARS if your references call for it. Otherwise build a custom style from colors, corner shapes, and font.

**Panel lines.** Draw connected lines in a single operation sharing exact endpoint coordinates. Every panel line shares one small texture slot — adding more lines costs triangles, not texture slots — and lines track future hull edits.

**Named colors.** Link strips, text, and fills to named palette colors so editing one color updates everything referencing it.

**Two proven orders:**

- **Exterior:** block-in, UVs, layers, glow, marks, panel lines, then **Pack**.
- **Interior:** trim sheet, strip mappings, displays, decal labels, then **Pack**.

## 7. Finish, light and glass

Guide id: `texture-finish`.

For each face, OpenShores sums ambient light, direct light (suns and lamps), and specular highlight, clamps the sum at full brightness, and multiplies that result by the texture color.

- Ambient light depends on face orientation: upward faces receive 100%, vertical walls receive 50%, and downward faces receive 0%.
- Texture color therefore represents the brightest color a face can ever show — paint base colors in full, even light.
- **Avoid baked shading.** Never paint dark recesses, shadowed undersides, cast shadows, top-down gradients, or baked highlights. The game multiplies your shading by live lighting, leaving dirty dark halos that never shift when light moves.

**Shine.** In the game engine and MCP API, `shine` values above `1` tighten specular highlights (and values below `1` disable them). In the app's **Surface › Finish** panel, the **Shine** slider runs from `0%` to `100%` (`0` to `1`), so specular highlights turn on at `100%`. `Reflectivity` sets strength from `0` to `1`. Group materials into three tiers: rough, medium, and polished.

- Highlights require a sun or lamp. Enclosed rooms have neither, so shine produces zero visible effect indoors — rely strictly on texture contrast inside rooms.
- Highlights multiply by the underlying texture color, making them weak on very dark materials.
- Clients with per-pixel lighting turned off evaluate highlights at vertices only, which drops small highlights on large faces.

**Self-lit and glow.** `Self-lit` pushes a face's lighting toward full brightness. Use it for lamps and screens, and use `0.4` to `1` on interior ceilings and downward-facing surfaces that receive zero ambient light. Avoid `1` on ordinary materials because it removes all shading. Glow adds color at face vertices multiplied by the texture, so it reads weakly on dark texels.

**Lamps.** Convert a part into a lens so it toggles with the ship's light switch. All Light lenses on a ship share one color, all Beacon lenses share one color, and all Strobe lenses share one color — only **Nav** lenses retain individual colors. For always-on fixtures, use the **Lamp** look.

**Glass and cut-outs.** Opacity below `1` makes a face transparent. Marks use `0.99` opacity because OpenShores alpha-blends soft letter edges only below `1`. Texels with alpha `0` cut hard holes through the face.

**Rooms.** Room lighting applies only to objects placed inside that room's group. Room light is nearly white, so add interior warmth using paint, textures, and glow.

## 8. Judge the result

Guide id: `texture-judge`.

Capture and inspect all of these renders:

1. From the distance in your brief, on two different sides.
2. From half that distance.
3. From four times that distance.
4. Under both lighting modes: Preview and the flight look.

| Problem | Cause | Fix |
|---|---|---|
| Every material looks like smooth plastic | Only base color varies | Revisit steps 5 and 7 |
| Two materials merge from far away | Base values are too close | Adjust brightness in step 2 |
| Dark halos around raised details regardless of light angle | Baked shading in the texture | Delete that layer |
| Crisp part sitting beside a blurry part | Mismatched texel density | Equalize density in step 4 |
| Stair-stepped lines | Painted lines narrower than 2 texels | Widen lines or switch to panel lines |
| Unreadable text | Letters too small, or spanning seams/steps | Enlarge on flat faces, or use a mark |
| Backwards text or duplicated stains | Mirrored faces share texels | Enable **Own texels** and re-unwrap, or use **Mirror Copy** |
| Round holes stretched into ovals | Strip aspect ratio mismatches face height | Preserve proportions or use a closer-height strip |
| Broken trim continuity along an edge | Faces lack a shared edge, or strip wraps a closed loop | Map the hidden side last |
| Dark spot where panel lines meet | Connected lines styled differently | Draw connected lines in one step |
| Noticeable tiling pattern | Landmark in the tile or excessive contrast | Remove landmark and soften contrast (step 5) |
| Stretched pattern | UV distortion | Unwrap again |
| Directional grain running two ways on one part | Packer rotated UV islands | Re-pack with rotation disabled |
| Color banding or speckles after commit | Indexed sheet hit its 256-color limit | Reduce variation contrast, or switch to full color (4x bytes) |
| Black ceiling or underside | Downward face gets zero ambient light | Add `Self-lit` |
| Wrongly lit object inside a room | Object sits outside the room's group | Move its parts into the room group |
| Shine has no effect | Enclosed room, `Shine` below `1`, or fully self-lit face | Review step 7 |
| Missing dust where one part passes into another | Inner-corner mask ignores intersecting geometry | Use `height` / `faces` rules or paint manually |
| Wear cuts off on a straight line | Mask lacks noise, or hit the layer's texture boundary | Add mask noise, or extend the layer onto the neighboring texture |

Always fix the root cause instead of painting over artifacts.

Stop when all four checks pass:

- Someone unfamiliar with your brief can name every material from the brief distance.
- Every item in your brief shows clearly in a render, with nothing unrequested added.
- None of the faults in the table remain.
- Your last layer produced a visible improvement.

Commit the sheets and save the design. Check Drydock's notes for any colors dropped during palette quantization — OpenShores makes the final visual call.
