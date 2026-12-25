# Texturing

This page gives the procedure to texture a ship or an object in Drydock. It is for you and for Claude. Claude reads the same procedure in the guide, one page for each step: `get_guide` gives the index, and `get_guide` with an id gives one page. The ids are in each section below.

The procedure tells you how to do the work. It does not tell you how your ship must look. You make that decision in step 1.

The facts about the game come from its source code. For the panels and commands of the app, refer to [Textures](guide/textures.md). For the tools that Claude uses, refer to [Claude tools](claude-tools.md#textures-and-layers).

## Preparation

Complete the shape first. If you change the shape after you paint, you must paint again.

Do the steps in sequence. Each step uses the result of the step before it.

## 1. Write the brief

Guide id: `texture-brief`.

Write a brief before you set a color. The brief is a short list:

1. The materials, and the parts or faces where each material is.
2. The difference between materials that are adjacent: color, variation of the color, the size of the surface pattern, shine. If two adjacent materials have no difference, they look like one material.
3. The one or two areas where the eye must go, and the large areas that stay calm.
4. The condition: new, kept, worn or neglected. Give the cause: hands, feet, weather, heat, cargo.
5. The nearest distance, in feet, from which a player usually sees the object. Also the light: outside, a closed room, or a room with sun.
6. The text that a player must read, and the faces that get the colors of the empire.

Read colors from more than one reference image. The color in a photo is the color of the material multiplied by the light of that day. Describe what you see. Do not use only the name of the material. "Dark gray, a little blue, with fine lines along the length" can be drawn. "Metal" cannot.

If there are no references, Claude asks you: What is each part made of? Is it new or used, and who uses it? What must a person see first? Is it plain or busy? Where does the player stand? Claude does not use a look of its own to fill a gap. It shows you two or three flat-color options on the object, and you make the decision.

## 2. Block in the color

Guide id: `face-colour`.

Give each face the base color of its material as flat paint. Paint needs no UVs, and one command changes it. Thus this is the time to make sure that the base colors are correct, that adjacent materials are different, and that the eye goes to the correct area.

Look at the result from the distance in the brief, and from much farther. If two materials look the same from far away, make one lighter or darker. A difference in light and dark stays visible at a distance. A difference in hue does not.

The block-in is not the finished surface. Color is only one of the five properties that show a material (step 5). If you stop here, all the materials look like the same smooth plastic.

Paint has an alpha value. The alpha is the quantity of the texture that the paint hides. When a face gets a texture later, remove the paint, or keep it with a low alpha as a tint.

## 3. Carriers

Guide id: `texture-carriers`.

A design has 15 texture slots, 120,000,000 bytes of memory and 14,000,000 bytes of compressed size. An image costs its number of pixels multiplied by its depth:

| Depth | Bytes for each pixel | 1024 x 1024 | 2048 x 2048 |
|---|---|---|---|
| 1 bit (two colors) | 1/8 | 131,072 | 524,288 |
| Indexed (256 colors, the default) | 1 | 1,048,576 | 4,194,304 |
| Full color | 4 | 4,194,304 | 16,777,216 |

An image can have each side from 1 to 2048 pixels, in any shape. A long thin object uses a long thin image.

A slot is there for you to use. An empty slot at the end is not a benefit. Use a slot when it makes a material different from its adjacent materials at the distance in the brief, and when a cheaper carrier cannot do this.

| Carrier | Use | Cost | Unsuitable for |
|---|---|---|---|
| Geometry | Parts that change the outline or catch the light at the distance in the brief | Triangles, approximately 200 bytes each | Fine patterns |
| Paint on the face | The block-in, very small faces, a light tint on a texture | Almost nothing | Variation, grain, joins, wear |
| A repeating texture (`draw_picture` makes one) | A material on a large area, or with fine grain | One slot and a small image | Marks that occur only one time |
| A shared sheet | Many small images that Drydock puts on one sheet | One slot for all of them | Repeat |
| A trim sheet | Long materials, edges, borders, frames and rails. Each is a strip that continues along its length, and faces lie along one strip | One slot for all the strips | Marks that occur only one time |
| Marks and decals | Names, numbers, emblems and labels | 1/8 byte for each pixel for text. Many share one slot | Large areas |
| Panel lines | Lines that are too fine for a sheet. They are thin strips above the hull | Triangles. All the lines share one slot | Color areas |
| Displays | Panels with words that give light | A part of a sheet. Many share one slot | Live data. The displays of the game do this |
| A painted sheet for one object | Wear in its correct place, variation across the full object, marks | One slot and the most bytes | Fine grain, because its pixels are divided across all the faces |
| Finish and glow | The effect of light (step 7) | Nothing | Patterns |

Most objects use two or three carriers together. Write the plan as a table: material, carrier, slot, image size, depth, bytes. Compare the totals with the free slots and the free memory. `palette_report` and `memory_breakdown` give these numbers.

Step 6 tells how to make trim sheets, marks, displays and panel lines.

## 4. UVs and density

Guide id: `texture-uvs`.

Density is the number of texels for each foot. The correct density puts approximately one texel on one pixel of the screen at the distance in the brief. For a screen that is 1080 pixels high:

**texels for each foot = 1158 / distance in feet**

This gives 232 at 5 ft, 58 at 20 ft and 23 at 50 ft. Select the density one time and use it on all the faces. A low density is not what you see. You see two different densities that are adjacent. Keep adjacent faces in a quarter of the same value.

- **Repeating textures.** The density is the width of the image in pixels divided by the size of one repeat in feet.
- **Trim sheets.** Map the faces to a strip. The height of the strip goes across the height of the faces, and the strip continues from part to part. You do not calculate UVs. For a shape that you unwrapped, use Snap to strip. You can also mark strips on a finished picture, and use it in the same way.
- **Painted sheets.** Unwrap for Painting gives each face its own texels on a new sheet. Drydock gives one texel to a face that you cannot see from outside.
- **Seams.** Put a seam where the object has an edge: a sharp corner, a join between materials, a hidden side. A seam across a smooth face breaks the grain.
- **Mirror images.** They use the same texels, unless you set Own texels. This halves the bytes. But text is then mirrored on one side, and a stain shows in two places. Mirror Copy makes a copy of a part on which the text is correct.
- **Turned islands.** Pack can turn an island a quarter turn. Then a grain that you draw along the sheet goes in two directions on the object. Set this before you draw.
- **Non-square images.** In Drydock, the size is the width of one repeat, and the height follows the shape of the image. Only the method By Facing makes the height equal to the width, as the game does.

`uv_islands` gives the lowest, middle and highest density and the stretch. Then it lists the islands, 20 in one answer, and those that are most different from the others are first. The checker display shows stretch.

## 5. Make the picture

Guide ids: `texture-picture` and `texture-script`.

Five properties show a material. Write one line for each property, for each material:

1. **Base.** The color in even light.
2. **Variation.** How much the color changes across some feet of surface.
3. **Grain.** The smallest pattern, with its size in inches and its direction.
4. **Joins.** How the pieces touch (gaps, seams, fasteners), and the distance between joins.
5. **Wear.** What occurred, and the cause.

If two materials have the same five lines, they look like one material. Change a line.

Paint in layers, from the largest shapes to the smallest: base, variation, joins, grain, wear, marks. Use one layer for each. Look at the result after each layer, from the distance in the brief. When a new layer makes no visible difference, remove it and stop.

- **Base.** A fill layer for each material, with a mask of its faces.
- **Variation and joins.** `draw_picture` draws an image from a list of steps: noise, lines, threads and shapes. Give it the density of the sheet, and all the lengths are in inches. The image becomes a new layer. For variation, use gray noise, set the blend to Overlay and use a low opacity.
- **Grain.** Calculate its size in texels: inches multiplied by the density, divided by 12. If the result is less than 2 texels, the sheet cannot show the grain. Then put the material on a repeating texture. `draw_picture` makes this texture when you give it faces. Use the projection `repeat`, so that the faces show the image at its correct size.
- **Test.** Without a texture and without faces, `draw_picture` only shows the image, and nothing changes.
- **Scripts.** Use a script only when the steps cannot do the work: the same work on many textures, an image that depends on the design, or a rule of your own for each pixel. A script has `api.drawPicture`, `api.tileNoise` and `api.pixelsPng`. A layer or a new texture takes the PNG. No file is necessary.

**Causes of wear.** Each mark must have a cause that you can name. Remove a mark that has no cause. The mask of a layer can find the location of a cause from the shape of the ship. Refer to [Painted textures](guide/painted-textures.md).

| Cause | Location | Mask rule | Appearance |
|---|---|---|---|
| Rubbing (hands, feet, cargo) | Outer edges, corners, handles, the path where persons walk | `outer-edge` | The top coat becomes thin, and the material below shows |
| Settling (dust, soot, spills) | Inner corners, the bottom of a wall, faces that point up | `inner-corner`, `height`, `facing` up | A color of its own, with an edge |
| Running (leaks, rain, exhaust) | Below an opening or a fastener | `height` | A streak in the direction of gravity or of the flow, that fades |
| Heat and sun | The side that points to the source | `facing` | A change of color |

The noise of a mask breaks its border, so that the border is not a straight line. A rule `faces` keeps the wear on one material.

A mask for inner corners is for material that settles there. It is not for shade. Do not make a recess darker to make it look deep. Refer to step 7.

A mask finds an inner corner only where two parts lie on one another. Where one part goes through a different part, it finds no corner.

**Lines and text.** A line that is less than 2 texels wide breaks into steps on a color sheet. Use a panel line (step 6). Text is a layer of its own, and you can change it later. Put text on flat faces that have no breaks. Capital letters must be a minimum of 10 texels high.

**Invisible repeats.** The tile must have no landmark, that is, no mark that occurs only one time. Keep the contrast in the tile low. Put the large variation on the faces, as paint with a low alpha that is different on each panel. To do a test, look at ten repeats in one view. If you can count them, find the mark that your eye uses, and remove it.

## 6. Trim sheets, lettering, displays and lines

Guide id: `texture-sheets`.

Drydock makes these from a small number of settings and keeps the settings. You can change a word, a height or a color later, and Drydock draws the result again. In the app, use **New** over the list of textures on Surface. Refer to [Textures](guide/textures.md). Claude has a tool for each. Refer to [Sheets, marks and panel lines](claude-tools.md#sheets-marks-and-panel-lines).

**Trim sheets.** Make one strip for each long material, border and rail.

- Give a strip the height of the faces that it is for.
- Give it a picture that repeats, for its grain. Without grain, the strip looks like smooth plastic. Drydock copies the picture into the sheet.
- Add lines for the joins. A highlight line is a lighter edge of the material. It is not light.
- Then put the faces on the strips. The strip continues from part to part. If the faces and the strip have very different heights, use a different strip, or keep the proportions. If you do not, round holes become oval.
- When you change the strips later, each face stays on its strip.

A sheet can have a maximum of 85 strips.

**Lettering.** Ask for the font. The two fonts of Drydock are a plain one and a narrow one. You can also use a font file of your own. Drydock copies it into the `textures` folder. If you share the folder, you share the font, so make sure that its license permits this.

- On the hull, use a mark. The hull must be flat at that location, and nothing can be above it. If the mark does not fit, Drydock gives the reason and the largest height that fits. On a hull with a small curve, the mark can follow the bend.
- A mark can have a copy on the other side of the ship. The text of the copy is not mirrored.
- For the name of the ship, the captain or the empire, use the name decals of the game. The game writes the text in them.
- On a sheet, text is a layer.
- On one face of an object, use a decal.

**Displays.** First know the purpose of the display, who reads it, and from what distance. Give the words. Drydock fills the remainder with text that has no meaning. The style comes from your references. Use the LCARS style only if the references show it. You can make a style of your own from colors, corners and a font.

**Panel lines.** Draw the lines that touch each other in one step, and give them the same point where they touch. All the lines share one small image, thus more lines do not use more slots. They use triangles. The lines follow the hull when you change it.

**Named colors.** A strip, a text or a fill can use a color by its name. When you change this color, all of them can change with it.

**Two sequences.** Use the one that agrees with your work:

- **Exterior:** the block-in, the UVs, the layers, the glow, the marks, the panel lines, then Pack.
- **Interior:** a trim sheet, the faces on its strips, the displays, the labels as decals, then Pack.

## 7. Finish, light and glass

Guide id: `texture-finish`.

For each face, the game adds three values: the ambient light, the light from suns and lamps, and a highlight. It limits the sum to full light. Then it multiplies the image by the result.

- The ambient light depends on the direction of the face. A face that points up gets all of it. A wall gets half. A face that points down gets none.
- Thus the color in the image is the brightest color that the face can show. Draw each base color as it is in full, even light.
- **Shade.** Do not put shade in an image: no dark recesses, no dark lower sides, no shadows, no light from above, no highlights. The game multiplies your shade by its own shade, and your shade does not move with the light. It looks like dirt around each raised part.

**Shine.** `Shine` sets how small the highlight is. Below 1, there is no highlight. `Reflectivity` sets how strong it is, from 0 to 1. Put each material in one of three groups: rough, between, polished.

- A highlight needs a sun or a lamp. In a closed room there is none, and shine has no effect. In a closed room, only the images make the materials different.
- The game multiplies the highlight by the image. On a dark material the highlight is weak.
- If the client has per-pixel lighting off, the game calculates the highlight only at the corners of a face. A small highlight on a large face is then lost.

**Self-lit and glow.** `Self-lit` moves the light on a face toward full light. Use it for lamps and screens. Use a value from 0.4 to 1 for ceilings and lower sides in rooms, which get no ambient light. At 1, the face has no shading, so do not use 1 for an ordinary material. Glow adds a color at the corners of a face. The game multiplies glow by the image, so glow is weak on dark texels.

**Lamps.** A part can become a lens. A lens gives light when the light switch of the ship is on. The game shows all the Light lenses of a ship in one color, all the Beacon lenses in one color, and all the Strobe lenses in one color. Only each Nav lens keeps its own color. For a lamp that is always on, use the Lamp look.

**Glass and cut-outs.** An opacity below 1 makes a face transparent. A mark has an opacity of 0.99, because the game blends the soft edges of its letters only below 1. A texel with alpha 0 makes a hole in the face.

**Rooms.** The room lights an object only if the parts of the object are in the group of the room. Room light is almost white. Warm color in a room comes from paint, images and glow.

## 8. Judge the result

Guide id: `texture-judge`.

Make these renders, and look at each one:

1. From the distance in the brief, from two sides.
2. From half the distance.
3. From four times the distance.
4. In the two lights: Preview and the flight look.

| Problem | Cause | Correction |
|---|---|---|
| All the materials look like one smooth plastic | Only the base colors are different | Step 5, and step 7 |
| Two materials look the same from far away | The base colors are too near in light and dark | Step 2 |
| Dark marks around raised parts, the same in each light | Shade in an image | Remove that layer |
| A sharp part adjacent to a part that is not sharp | Two densities | Step 4 |
| A line in steps | The line is less than 2 texels wide | A wider line, or a panel line |
| Text that you cannot read | The letters are too small, or they go across a seam or a step | Larger letters on flat faces, or a mark |
| Mirrored text, or one stain in two places | Mirror images use the same texels | Own texels, then unwrap again. For a part: Mirror Copy |
| Round holes that are oval | A strip on faces of a different height | Keep proportions, or a strip with a nearer height |
| A strip that is not continuous at one edge | The parts have no common edge there, or the strip goes around a closed shape | Map the hidden side last |
| A dark spot where panel lines touch | Lines with two different looks | Draw the lines in one step |
| Repeats that you can count | A landmark in the tile, or too much contrast | Step 5 |
| A pattern that is stretched | Stretch in the UVs | Unwrap again |
| Grain in two directions on one piece | Pack turned the islands | Pack with no turns |
| Bands or dots after a commit | The sheet holds 256 colors | Less contrast in the variation, or full color for that sheet (four times the bytes) |
| A black ceiling or lower side | No ambient light on a face that points down | Self-lit |
| An object in a room with incorrect light | The parts are not in the group of the room | Put them in the group |
| Shine with no effect | A closed room, a shine below 1, or a face that is fully lit | Step 7 |
| No dust where one part goes into a different part | A mask finds a corner only where parts lie on one another | A `height` or `faces` rule, or an image that you draw |
| Wear that stops at a straight line | The mask has no noise, or the line is the border of the texture of the layer | Noise in the mask, or the same layer on the adjacent texture |

Correct the cause. Do not paint on top of a fault.

Stop when all of these are true:

- A person who does not know the brief can name each material from the distance in the brief.
- You can point to each item of the brief in a render, and the object has nothing that is not in the brief.
- You see none of the faults in the table.
- The last layer made a visible difference.

Then commit the sheets and save the design. The notes tell you which colors a sheet could not hold. The game makes the last decision.
