// SPDX-License-Identifier: MIT
// What the tool list says of a field where its own description is long. A client that holds no tools back sends the list
// with every request, so the list says what a caller needs to pick the tool and fill the field right the first time;
// tool_help gives the description itself, with its limits and rarer cases. listing.ts puts these in; the schemas keep
// their own words, which the edits' tests, the app's forms and tool_help read.
//
// Said once in the server's instructions and so left out here: how faces are given, what include does, and the numbers of states.
//
// To write one: keep the unit, the default, what is needed first and what can't be undone. Leave out what a refusal
// says by itself, what the field's name and type say, and what the server's instructions say of every tool.
import type { JsonSchema } from './tool';

type Texts = Readonly<Record<string, string>>;

/** For `generate` of a tool used less often: an object, whose kinds are named in apply_texture and by tool_help. */
const LIKE_APPLY = "as apply_texture's: { kind, options? }";
/** Keep an `anyOf` field's own arm descriptions while dropping the outer description. */
const KEEP_ARMS = '\0keep-arms';

/** By the description itself, wherever it stands. A key that ends in ... stands for every description that starts so. */
const SAID: Texts = {
  // Parts against each other, references and scripts in files.
  'two parts against each other, ...': 'two parts: gap or depth, nearest, at a point or from-to',
  'with from_planes: true lays ...': 'with from_planes: laid by its coordinates, not centered',
  'these parts alone, in place of parts': 'these alone',
  'a pixel [x, y] on the background...': 'a pixel on it',
  "true adds each hull part's own volume...": 'each part, and what overlaps',
  "the plane's id, as list_references gives it ('ref-1'); with mark...": 'ref-1; all shown with mark',
  'true for the ship beside it...': 'the ship beside it',
  'a place in the ship, [x, y, z]: lines...': 'a place in the ship to draw on it',
  "in place of code: a script file, a full path or relative to the design's folder": 'in place of code',
  'plain values the script reads as ...': 'read as values.name',
  'script files run before it...': 'script files run first',
  "the script: an async function's body; or file": "an async function's body",
  'true to draw the profiles, points numbered, and make nothing': 'only draw the profiles',
  'an end rounded by a radius in feet, for a closed end...': 'radius, feet',
  'radius, feet': '',
  'text': '',
  "a section: [u, v] points, or ...": 'points in order round it',
  'the section for every point, or ...': 'for every point, or one each',
  'plain floor and ceiling show default pictures of their own ...': 'false: plain floor and ceiling show what the walls show; else pictures of their own, up to 2 slots',
  'plain walls, floor and ceiling show one flat color ...': 'all plain surfaces in one flat color, no texture, no slot',
  'for a new one: plain walls, floor and ceiling show one flat color ...': 'one flat color, no texture',
  'for a new one: plain floor and ceiling show ...': "false: floor and ceiling as the walls",
  'to the outside: its outline at the hull; ...': "to the outside: its outline at the hull, [x, y] or [x, y, bulge] each, from the middle on the floor; as in the room when left out",
  'a number': '',
  'a whole number': '',
  'a part id, as the design lists it': 'part id',
  'a list of part ids, e.g. [12, 14]': 'part ids',
  'a transform: 16 numbers, a 4x4 matrix row by row': '4x4 matrix, row by row',
  "a transform: 16 numbers, a 4x4 matrix row by row, bottom row 0, 0, 0, 1": '4x4 matrix, row by row',
  "a group name (a room's name puts the part in that room's light)": "a room's name gives its light",
  'offers for room on the palette that ...': 'offers a refusal named, once the user agrees',
  'the faces: one entry per part, e.g. [{ part: 12 }]': '',
  "one part's faces to lay out": '',
  'the faces: UV selections, e.g. ...': 'e.g. [{ part: 12, faces: [0, 3] }]',
  "the faces: { shapes: [{ shape: 'box', ...": "e.g. { shapes: [{ shape: 'box', args: [[0, 0, 0], [4, 4, 1]] }] }",
  // Points, edges and faces of a part.
  'elements of the part: { points: ...': '',
  'faces of the part: { faces: ...': '',
  'what slides: { points: ...': '',
  'an edge of the part: { a, b...': '',
  'one corner [x, y, z], within 0.003 mm ...': '[x, y, z] a corner',
  'the other corner [x, y, z]': '[x, y, z]',
  'a point [x, y, z]; the edge nearest it is used...': '[x, y, z] a point by the edge',
  "a door's, landing gear's, lift's or turret's state (a door: 0 ...": '',
  "a door's, gear's, lift's or turret's state": '',
  // UVs.
  "the faces' UVs ('base', the default) or their effect UVs ('effect')": '',
  "copy the result to every other state's same face...": 'all states',
  "do the same in every other state's same face...": 'all states',
  "keep how a picture's faces look (true there by default)": "keep picture's look; true",
  "re-lay a picture's pixels so the faces keep their look...": "re-lay pixels to keep look; false",
  "the image's width over its height...": "width/height; 1",
  // Pictures.
  "a PNG file: a full path, or relative to the design's folder": 'a PNG file',
  "a texture the core draws: { kind, options }, the options ...": 'drawn by Drydock',
  'a texture the core draws: { kind, options }': 'drawn by Drydock',
  "'auto' (1-bit for two tones, else 8-bit indexed, the default), ...": "bits a pixel: 32 is full color, 'auto' (the default) 1 for two tones, else 8",
  'dither the color reduction': '',
  "'keep', 'repeat', 'facing', 'box', 'cylinder', 'plane' or ...": "'keep', 'repeat', 'facing', 'box', 'cylinder', 'plane' or 'fit'; auto if omitted",
  "with faces: 'keep', 'repeat', ...": "with faces: 'keep', 'repeat', 'facing', 'box', 'cylinder', 'plane' or 'fit'; auto if omitted",
  "for a picture that isn't the layers' size: 'resample' ...": "for a picture of another size, refused without it: 'resample' (stretch) or 'middle' (centered, cut)",
  // Rooms and joints.
  'the user agreed to lose a walkable space made outside Drydock...': 'the user agreed to lose a walkable space made outside Drydock',
  "the joint's key, such as \"link-4\", ...": 'a joint, "link-4" or "Galley - Hall"',
  "the doors and landing gear: { doors, gear, ...": 'each left out is as in flight',
  "the prop library design (.SoH), from this design's folder...": "a prop library (.SoH) from this design's folder; Props.SoH when left out",
  "the design-level slot: cnc, ...": 'cnc, hull, lifeSupport, maneuverDrive, powerPlant or capacitor',
  "a design-level slot (cnc, ...": 'design slot or system category (shield, ftl, weapon, weaponBay, turret, transporter, sensor, medic)',
  'the id of an engineer, fire control, ...': 'in place of slot: a station, console or turret by id',
  "settings by name, as settingSpecs ...": 'settings by name (describe_part_type lists them); a choice takes its number',
};

/**
 * By the names of the object's fields, in their order and with a space between, then by the field: the fields no caller
 * fills left out, and make_room. Names that end in ... stand for every object whose fields start so.
 */
const FIELDS: Readonly<Record<string, Texts>> = {
  // Shapes many tools share.
  'part faces state include': { part: '', faces: '', state: '', include: '' },
  'part state face corner': { face: 'a stored face', corner: 'tris order, 3 each' },
  'seed maxAngleDeg': { seed: 'a face, and all it reaches', maxAngleDeg: 'bend between neighbors; 20' },
  box: { box: 'low, high corner' },
  'like by': { like: 'faces alike to these', by: '' },
  'colorTheme texIndex surfaceEffect opacity reflectivity selfIllumination shine paint': {
    colorTheme: '', texIndex: 'palette slot', surfaceEffect: '', opacity: '0 to 1, opaque', selfIllumination: '0 to 1, its own brightness', paint: '',
  },
  'spec a r g b pad': { spec: '1: RGB', a: '0 to 65535', r: '0 to 65535', g: '0 to 65535', b: '0 to 65535' },
  shapes: { shapes: '' },
  'shape args': {
    shape: '',
    args: "in order: box(min, max); wedge(min, max, slope), slope 'x+', 'x-', 'y+' or 'y-' the high side; cylinder(c, r, h, segments?), c its base; sphere(c, r); extrude(profile, from, to, axis?), profile [[u, v], ...]; mesh(vertices, polys), polys vertex indices counter-clockwise from outside; tool_help has the others",
  },
  roundedRect: { roundedRect: '' },
  ellipse: { ellipse: '' },
  spline: { spline: '' },
  mirror: { mirror: '' },
  chamfered: { chamfered: '' },
  'width height radius segments': { width: '', height: '', radius: 'one, or one each for +u+v, -u+v, -u-v, +u-v', segments: 'a corner; 4 by default' },
  'width height segments': { width: '', height: '', segments: '16 by default' },
  'control points kind': { control: "bezier: end, handle, handle, end, ...", points: 'how many it makes', kind: "the first by default" },
  'half axis': { half: 'from the axis round one side and back to it', axis: "'v' by default" },
  'points chamfer': { points: 'corners', chamfer: 'feet cut from each, or one each' },
  'origin u v': { origin: '', u: 'unit length', v: 'unit length, square to u' },
  'origin u v profile': { origin: '', u: 'unit length', v: 'unit length, square to u; the loft runs along u × v' },
  'axis at keep': { axis: "square to the plane; 'x' by default", at: '0 by default', keep: "the side kept; 'positive' by default" },
  'file': { file: 'a painted mask, already loaded' },

  // render_view, draw_picture.
  'view views camera look ...': {
    view: "front, back, left, right, top, bottom, three-quarter (the default), three-quarter-rear, or 'window' (what the user's tab shows, in the app)",
    views: 'several, on one sheet at one scale',
    camera: 'your own, in place of view',
    look: "'preview' (the default), 'edit', 'flight' (as the game draws it under way) or 'form' (to judge a shape)",
    color_parts: 'a color for each', only: 'the others as faint outlines', ruler: 'marks in feet',
    camera_name: 'keeps the camera; alone, uses it', before_after: 'the last change',
    join: 'where two parts meet, close; height_ft: feet high', section: 'a slice at x, y or z, or point and normal; numbers: outlines as points',
    size: 'pixels a side; 768, or 512 for each of views, when left out',
    cutaway: 'cut in half along the view; one of cutaway and cut_height',
    cut_height: 'cut away everything above this z, feet',
    overlays: "'problems' marks the check's with numbers the text lists",
    highlight: 'part ids to draw in orange, through what hides them',
    references: 'draw the shown reference pictures',
    sketches: 'draw the shown sketches', save: 'a .png to write it to as well',
    as_user: "honor hidden parts and local view; with 'window', tab display and cuts too",
    icon_parts: "with look 'edit': whose icons to show",
    display: "'solid' (default), 'wireframe' or 'face_orientation' (back faces in red)",
    effects: "surface effects; 'live' default",
    effect_time: "game clock seconds for effect animation",
    models: 'draw game furniture',
    alert: "screen alert state",
    ship_state: "dark background; for 'shields' use a distant camera. Left out: idling",
    damage: 'hull lost, 0..1',
    gear_state: "'stored' (default), 'extended' or 'retracted'",
  },
  'eye target up fovDeg orthoHeight': {
    eye: '[x, y, z]', target: '[x, y, z] the point it looks at', up: 'z by default', fovDeg: 'vertical; 70 by default', orthoHeight: 'feet from bottom to top, for a view without perspective',
  },
  'width height steps px_per_ft ...': {
    width: "1 to 2048; a layer's own when left out",
    height: '1 to 2048',
    px_per_ft: 'with it, lengths in the steps are inches; without, pixels',
    repeats: "without a seam: true (the default), only 'across' or 'down', or false",
    texture: 'a texture with layers (tex-3): a new layer on top',
    layer: 'with texture: the layer (layer-2) whose picture it replaces',
    faces: 'in place of texture: put it on these, e.g. [{ part: 12 }]',
    size: 'with faces: feet across one repeat',
  },
  'kind name color ramp blend ...': {
    name: 'for later steps to use its gray',
    color: "[r, g, b] or [r, g, b, a], 0 to 255, or a color of the design by name",
    ramp: '[[0, color], ..., [1, color]] in place of color: the gray picks it',
    mask: 'earlier steps, by name',
    of: 'blur, levels, warp: the step to change; the picture so far when left out',
    size: 'noise, warp: a blotch; box, ellipse: [width, height]',
    octaves: 'noise, warp: 1 to 8',
    from: 'levels; gradient: the place where it is 0',
    to: 'levels: what they become; gradient: where it is 1',
    round: 'gradient: from the middle out',
    middle: 'levels',
    spacing: 'lines; threads: [down, across]',
    width: 'lines, path; threads',
    angle: 'lines: clockwise, 0 runs across',
    profile: 'lines',
    over: 'threads',
    under: 'threads',
    shift: 'threads, lines, a grid',
    show: 'threads',
    shape: 'shape, scatter',
    points: 'polygon, path',
    outline: 'a rim this wide',
    at: 'shape: a place or several',
    every: 'shape: a grid, [across, down]',
    turn: 'degrees clockwise; scatter: [least, most]',
    count: 'scatter',
    grow: 'scatter: times its size',
    tone: 'scatter: of its gray',
    where: 'scatter: likely where this step is light',
    by: 'blur, warp: how far',
    soft: 'the length an edge fades over',
    vary: 'lines, threads, shape: 0 to 1, a gray of its own for each',
  },

  // Layers of a texture.
  'texture layer image fit': { texture: 'a texture painted in layers (start_texture_layers), like tex-3', layer: '', image: 'a PNG file' },
  'kind like name fill mask text screen at': {
    kind: "'paint' (empty), 'fill', 'image', 'text' or 'screen'; left out for a copy", like: 'the layer to copy, like layer-2', name: '', fill: 'a color or gradient',
    mask: 'where it shows; everywhere when left out', text: 'as large as fits its box', screen: 'a display', at: 'from the bottom, 0 the lowest; on top when left out',
  },
  'name visible opacity blend mask fill text screen': { visible: '', opacity: '', blend: '', mask: 'where it shows; null: everywhere', fill: "a fill layer's color or gradient" },
  'text font color rect align hard': { text: 'one line', color: 'white by default', rect: '[x, y, width, height] px from the top left; the sheet by default', align: '', hard: 'no soft edges, for a 1-bit sheet' },
  'layout style rect palette title ...': {
    layout: 'a refusal names those that fit the box', rect: '[x, y, width, height]', palette: "one of the style's", title: '', labels: 'filler words when left out', values: 'filler numbers when left out',
    seed: 'other filler', panelFt: "the panel's shorter side; 0.75", distanceFt: 'read from; 3.5, a doorPanel 5',
  },
  'part state at': { part: '', at: "the face's corners" },
  'rules noise faces': { rules: '', noise: 'eats into its borders' },
  'kind how within fade sharper': {
    kind: "'outer-edge' (where wear shows) or 'inner-corner' (where dust settles)",
    how: "'both' (where the rules before it are and this is; the default), 'either' or 'not' (where they are and this isn't)",
    within: 'feet from the edge', fade: 'feet it dies away over', sharper: 'edges that turn more, degrees; 30 by default',
  },
  'kind how from to over fade': {
    kind: '', how: 'as above', from: 'low end', to: 'high end', over: "heights in the ship (the default) or over a room's floor", fade: 'feet; 0.5 by default',
  },
  'kind how toward within fade': { kind: '', how: 'as above', toward: '', within: 'degrees off it; 60 by default', fade: 'degrees; 20 by default' },
  'kind how': { kind: 'only those in faces', how: 'as above' },
  'size amount seed': { size: 'a blotch, feet', amount: '0.5 by default', seed: '' },
  rgba: { rgba: '0 to 255 each' },
  'kind from to colors': { kind: '', from: '', to: '', colors: '' },

  // Making hulls and parts.
  'id cutter opts': { cutter: 'shapes, another part, or a prism of a profile' },
  'profile frame depth standoff': { frame: '', depth: 'feet it reaches in, against u × v', standoff: 'feet it starts outside, along u × v; 1 by default' },
  'mode faceAttributes keepCutter mergeFlat': {
    mode: "'pocket' (stops inside), 'hole' (runs through), 'subtract' (boolean minus), 'intersect' (keeps overlap) or 'union' (joins them)",
    faceAttributes: "for the new faces, over those of the part's first cut face",
    keepCutter: 'keep cutter part; false by default after subtract and union, else true',
    mergeFlat: 'merge flat faces the cut touched',
  },
  maxDeg: { maxDeg: '0.3 by default' },
  'spec opts': { spec: 'sections along an axis, on frames, or a profile along a path', opts: '' },
  'axis sections caps ...': {
    axis: '', sections: 'in order along the axis',
    caps: "'both' (the default), 'start', 'end' or 'none'", shading: "'smooth' (the default) or 'flat'",
    uv: "'along' (the default) or 'none' (planar)", uvTileFt: "feet of a v repeat, with one u repeat round; left out, repeats of 2 m both ways, whole ones round",
    match: "'exact' (the default: the same number of points in each section) or 'arc-length' (adds points to the smaller)",
  },
  'profile at': { at: 'along the axis, feet' },
  'frames caps ...': {
    frames: 'in order; neighbors must not cross',
    caps: "'both' (the default), 'start', 'end' or 'none'", shading: "'smooth' (the default) or 'flat'",
    uv: "'along' (the default) or 'none' (planar)", uvTileFt: "feet of a v repeat, with one u repeat round; left out, repeats of 2 m both ways, whole ones round",
    match: "'exact' (the default: the same number of points in each section) or 'arc-length' (adds points to the smaller)",
  },
  'path profile scale up maxMitre blend caps ...': {
    path: 'points, or a smooth curve through some', scale: 'size of the sections; 1 by default', up: "the way the first section's v points; z by default",
    maxMitre: 'how far a bend may stretch a section; 2 by default', blend: "between perPoint sections on a curve; 'smooth' by default",
    caps: "'both' (the default), 'start', 'end' or 'none'", shading: "'smooth' (the default) or 'flat'",
    uv: "'along' (the default) or 'none' (planar)", uvTileFt: "feet of a v repeat, with one u repeat round; left out, repeats of 2 m both ways, whole ones round",
    match: "'exact' (the default: the same number of points in each section) or 'arc-length' (adds points to the smaller)",
  },
  'through points': { through: '', points: 'how many sections' },
  perPoint: { perPoint: 'one per path point' },
  'type group replace flatColor clearCuts': { type: "'Hull' (the default) or 'Mesh'", replace: 'a Hull or Mesh part that takes the faces and keeps its id and cuts', flatColor: 'one flat color, no texture', clearCuts: 'with replace, drops its cuts' },
  'host plates opts': { plates: '1 to 500' },
  'outline frame lift sink kind chamferDeg chamfer': {
    frame: 'the outline goes onto the host along -(u × v)', lift: 'feet above the skin', sink: 'feet its base goes below it; lift by default',
    kind: "'plate' (the default: sloping walls) or 'block' (upright walls, a top chamfer)", chamferDeg: "a plate's walls; 45 by default, 90 upright", chamfer: "a block's, feet; lift / 4 by default",
  },
  'into group faceAttributes': { into: 'a part to add them to, in place of a new one', faceAttributes: "over the host face's" },
  'type geom settings opts': {
    type: "by number (72) or name ('RoomVoid')", geom: "by the type's placement (describe_part_type): faces, a quad, or two ends", opts: '',
  },
  'at facing size up': { at: 'its center', facing: 'the way it faces' },
  'from to facing': { from: "one end; a ladder's bottom", to: '', facing: "the way a ladder's climber faces" },
  'group operator': { operator: "a station's, when not where the station puts them" },
  'distance height at facing': { distance: "feet before the screen's center", height: 'feet over the floor', at: 'the place itself instead', facing: 'a point they face instead of the screen' },
  'id edges opts': { edges: '' },
  'sharperThanDeg within': { sharperThanDeg: "every edge that bends more, but for a four-sided face's diagonal", within: 'only those wholly in this box: low and high corner' },
  'width segments profile': { width: 'feet cut back from the edge on each face', segments: 'by default at most 20 degrees each', profile: "'round' (the default) or 'chamfer'" },
  'a b opts': { a: 'part id; it takes the result', b: 'part id; deleted', opts: 'in a chain of three parts, fillet the middle to the base first' },
  'radius segments paint': { radius: KEEP_ARMS, segments: 'by default at most 20 degrees each', paint: "whose the strip takes; 'a' by default, 'split' half each" },
  'ids opts': { opts: '' },
  'levels mode creaseDeg creases maxTriangles': {
    levels: '1 by default; ~4x tris each',
    mode: "'smooth' (the default) or 'flat'",
    creaseDeg: 'sharp above this; 40 by default',
    creases: 'edges kept sharp/semi-sharp (weight 0..1)',
    maxTriangles: 'refused past it',
  },
  'a b weight': { a: '', b: '', weight: '0 smooth to 1 sharp (default)' },
  'near weight': { near: '', weight: '0 smooth to 1 sharp (default)' },
  'target maxErrorFt creaseDeg locked keepJoins': {
    target: 'one of the three; it stops early where the bound below is met',
    maxErrorFt: 'with triangles or ratio: how far the surface may move, feet; 0.0328 (1 cm) by default',
    creaseDeg: 'edges that bend more are kept as lines; 40 by default',
    locked: 'points that stay',
    keepJoins: 'keep the points where parts meet (the default); false can leave cracks there',
  },
  triangles: { triangles: 'for all the parts together' },
  ratio: { ratio: '0.5 halves them' },
  maxErrorFt: { maxErrorFt: 'as few as stay within this of the surface' },
  'id deform range': { deform: '', range: 'nothing moves before `from`; it grows until `to`, and past that the end state holds' },
  scale: { scale: 'at `to`; or two, across the axis: x→(y, z), y→(z, x), z→(x, y)' },
  angleDeg: { angleDeg: 'at `to`; negative turns the other way' },
  'angleDeg toward': { angleDeg: 'an arc of radius (to - from) / angle', toward: 'the way it bends, not along the axis' },
  'axis through from to ease': { axis: 'or a direction', through: 'a point on it where they count from; the origin by default', from: 'feet along the axis', to: 'feet; above from', ease: "'linear' (the default) or 'smooth'; not for a bend" },
  'thickness side rim': {
    thickness: 'feet, at least 0.01; refused, with one that builds, where the surface is too tight for it',
    side: "'in' (the default: the copy goes behind), 'out' (in front; the faces turn round) or 'both'",
    rim: "'flat' (the default) or 'smooth'",
  },
  'id plane opts': { opts: '' },
  'point normal': { point: '', normal: 'a trim removes the side it points to' },
  'mode within capAttributes': { mode: "'trim' (the default: removes one side, caps the cut) or 'split' (only adds the edges)", within: "with split: only in a rectangle round the plane's point", capAttributes: '' },
  'u halfU halfV': { u: 'its first direction', halfU: 'feet along u', halfV: 'feet along normal × u' },
  'id region opts': { opts: '' },
  'distance direction walls': { distance: 'feet; positive outward, negative inward', direction: "'normals' (the default: each face square to itself) or one way for all", walls: "lit; 'flat' by default" },
  'width mode': { width: 'feet; refused, with the widest that fits, where it would fold a face', mode: "'region' (the default: one border round them all) or 'each' (one a face)" },
  'id edge opts': { opts: '' },
  'count at': { count: 'evenly spaced; 1 by default', at: "one loop, this share of the way from a (or from the end nearer near); not with count" },
  'id endA endB opts': { endA: 'faces (removed), or an open loop by one of its edges', endB: 'the same', opts: '' },
  'part region': { part: 'only on endB: another part, joined to this one and deleted', region: '' },
  'part opening': { part: 'only on endB: another part, joined to this one and deleted', opening: '' },
  'segments curve strength twist faceAttributes': {
    segments: 'rows of faces; 1 by default, more on a smooth one',
    curve: "'straight' (the default) or 'smooth' (leaves each end square to it)",
    strength: 'how far a smooth one runs on before it turns; 1 by default',
    twist: 'points to turn the pairing by; 0 by default',
    faceAttributes: '',
  },
  'id sym': { sym: 'the plane, x = 0 by default, and the side kept, +x by default. The far side is dropped for a mirror image of the kept one, UVs too' },
  'axis at keep twin': { axis: "square to the plane; 'x' by default", at: '0 by default', keep: "the side kept; 'positive' by default", twin: "'new': make a mirrored part instead, this one unchanged; an id: that part takes the mirror image" },
  'links edits': {
    links: 'the parts to keep symmetric, each once. The far half is rebuilt from the kept half, its UVs and paint too; an edit of the far half alone is refused',
    edits: 'in order; any but editWithSymmetry. Read face numbers again after it',
  },
  'part axis at keep twin': { part: 'a Hull or Mesh part', axis: "square to the plane; 'x' by default", at: '0 by default', keep: "the side kept; 'positive' by default", twin: 'another part, there already, that becomes the mirror image; keep is not used' },
  'id spec opts': { spec: 'count takes in the part itself', opts: '' },
  line: { line: '' },
  radial: { radial: '' },
  'count step': { count: '', step: 'from each to the next, feet' },
  'count axis through sweepDeg': { count: '', axis: 'or a direction', through: 'a point on it; the origin by default', sweepDeg: '360 by default, evenly round; less puts a copy at each end' },
  'into linked': { into: "'parts' (the default: each a new part) or 'same' (more faces of this one; refused where copies touch)", linked: 'they share one surface: an edit to one changes all' },
  'clip uv falloff': { clip: 'points on them stay on them', uv: "the texture stretches with the points ('keep', the default) or stays still ('correct')", falloff: 'points around move too, less the farther away' },
  'reach shape connected': { reach: 'feet from the points named', shape: "how it fades; 'smooth' by default", connected: 'measured over the surface; false by default' },
  'factor side even flip clamp clip': {
    factor: 'share of the way to the next point: 0.5 is halfway; below 0, edges go to the other side', side: 'the way a factor above 0 goes', even: 'the loop takes the shape of the one ahead; false by default',
    flip: 'with even: of the one behind', clamp: 'stop at the next point; true by default', clip: 'points on them stay on them',
  },
  'points eye project': { points: 'end with first to close', eye: 'viewpoint outside part', project: 'project off-surface points; false by default' },
  'points along project': { points: 'end with first to close', along: 'flat view direction', project: 'project off-surface points; false by default' },
  'shape opts': { shape: '', opts: '' },
  'part step shape': { part: '', step: '', shape: 'null removes the cut' },
  'frame points lines areas plainLines next': { frame: '4x4 matrix', points: '', lines: '', areas: '', plainLines: '', next: '' },
  'id at corner': { id: '', at: '', corner: '' },
  'id ends straight hard handles held steps': { id: '', ends: '', straight: '', hard: '', handles: '', held: '', steps: '' },
  'id ring inner turned': { id: '', ring: '', inner: '', turned: '' },
  'type group bothSides flatColor alike': { type: "'Hull' default", group: '', bothSides: 'mirrored copy', flatColor: 'flat color', alike: 'live symmetry' },
  'part target opts': { part: '', target: '', opts: '' },
  'faces offset thickness direction maxDistance': { faces: 'all by default', offset: 'standoff ft; 0', thickness: 'shell ft', direction: 'projection dir', maxDistance: 'max ft' },
  'room opacity cutHull keepSource': { room: 'name, key or id', opacity: '0..1', cutHull: 'cut hull', keepSource: 'keep source' },
  'cutHull opacity room': { cutHull: 'cut/heal hull', opacity: '0..1', room: 'name, key, id, or null' },
  'paddingFt sections flatColor name': { paddingFt: 'clearance ft; 0.75', sections: '3..15; 7', flatColor: 'flat color; true', name: 'part name' },
  'rooms opts': { rooms: 'all if omitted', opts: '' },
  'part rays points axis side': { part: '', rays: 'instead of points/axis', points: '2D [u, v] ft (with axis)', axis: 'for points', side: "'positive' default" },
  'origin dir': { origin: 'ft', dir: '' },
  'part points to': { part: '', points: '', to: '' },
  'part lines to': { part: '', lines: '', to: '' },
  'part areas to': { part: '', areas: '', to: '' },
  'part to': { part: '', to: '' },
  'straight hard handles steps': { straight: 'else curved', hard: 'else soft', handles: 'two [x, y, z] or null', steps: '1..64 or null' },
  'shape across round turned': { shape: '', across: 'for oneWay', round: 'for smooth, 0..1', turned: 'flip diagonal' },
  'plainLines fromFaces': { plainLines: 'new lines straight', fromFaces: 'rebuild net from faces' },
  'basePivot baseAxis gunPivot barrel gunAxis sight': {
    basePivot: '[x, y, z]', baseAxis: 'outward; crew shoot on this side', gunPivot: '[x, y, z]', barrel: 'along muzzle',
    gunAxis: 'tilt axis; auto if omitted, null recomputes', sight: 'aim point',
  },
  'muzzle dir': { muzzle: 'shot origin', dir: 'shot direction' },
  'on at facing posture screen': { on: 'base or room', at: 'hips (seated) or feet (standing)', facing: "dir or 'screen'", posture: '', screen: '' },
  'details ignored shape_notes severity offset limit': { details: 'list each problem instead of grouped causes', ignored: 'include ignored', shape_notes: "add shape_notes", severity: "'error', 'warning' or 'note'", offset: '', limit: '1..200; 40 default' },
  'faces texture strip lay cut attempt keep_proportions flip turn along': {
    faces: '', texture: 'trim sheet', strip: 'strip name/id', lay: "'proportions', 'fit' or 'true'", cut: 'clip to strip', attempt: 'only report', keep_proportions: '', flip: '', turn: '', along: 'U direction',
  },
  'texture strips name density width_ft into': { texture: 'like tex-3', strips: '', name: '', density: 'px/ft', width_ft: '', into: 'palette slot' },
  'text font texture at height_ft color up normal mirror over_bends dry_run': {
    text: '', font: '', texture: '', at: 'center', height_ft: '', color: '', up: '', normal: '', mirror: 'mirror across ship', over_bends: '', dry_run: 'only report',
  },
  'room kind type at facing_deg attach_to whole_place on_station firing_point firing_part': {
    room: '', kind: '', type: '', at: '', facing_deg: '0=+x, 90=+y', attach_to: '', whole_place: '', on_station: '', firing_point: 'fire control: where shots start', firing_part: 'part it is on and goes with',
  },
  offset: { offset: 'feet from the picked edges, not along any of them' },
  'distanceFt elements': { distanceFt: 'feet; 1 at most', elements: 'only these points' },
  'id how': { how: '' },
  elements: { elements: '' },

  // Windows, doors, ramps and gear.
  'where at opts': { opts: '' },
  'room hull through': { room: 'a Room part, by id', hull: 'a Hull part, or several edge to edge', through: 'Mesh walls between them, cut too' },
  'center width height radius polygon direction up': {
    center: 'within 4 ft of the wall or skin', width: '', height: '', radius: 'of the corners', polygon: 'corners from the center in place of width and height, seen from outside',
    direction: "'skin' (the default: square to it), 'straight' or a vector out of the ship", up: '',
  },
  'glass jamb frame mullions ...': {
    jamb: 'the lining between the walls', frame: 'a raised rim', mullions: 'bars across the glass', row: 'several, their middle at center',
    panes: "a Window part for 'each' window (the default), one for 'all', or one a 'pane' between bars", blind: "'allow' one that sees nothing", group: '',
  },
  'slot colour colourTheme selfIllumination shine reflectivity opacity inset plating smooth': {
    colour: '0 to 1 each', colourTheme: '', slot: 'palette', selfIllumination: '', opacity: '0.25 by default', inset: 'feet in from the skin', plating: "keep the plating's look", smooth: 'shaded as one pane; true by default',
  },
  'slot colour colourTheme selfIllumination shine reflectivity splay eye': {
    colour: '0 to 1 each', colourTheme: '', slot: 'palette', selfIllumination: '', splay: 'degrees it opens inwards', eye: 'or along the sight lines from this point',
  },
  'slot colour colourTheme selfIllumination shine reflectivity width depth side': {
    colour: '0 to 1 each', colourTheme: '', slot: 'palette', selfIllumination: '', width: 'feet', depth: 'feet; 0.15 by default', side: 'outside by default',
  },
  'slot colour colourTheme selfIllumination shine reflectivity vertical horizontal width depth': {
    colour: '0 to 1 each', colourTheme: '', slot: 'palette', selfIllumination: '', vertical: 'how many', horizontal: 'how many', width: 'feet; 0.2 by default', depth: 'feet; 0.3 by default',
  },
  'count spacing along': { spacing: 'feet, middle to middle', along: 'across by default' },
  'eye aim up left right upward downward radius': { eye: 'a point in the room', aim: '+y by default', up: '', radius: 'of the corners' },
  'motion preset access sides helpers states': {
    motion: "left out: a rebuilt door's own, else a slide into the wall's pocket, or a swing where there is none",
    preset: "the size the leaf is compared with; 'hatch' when a side is outside",
    access: '0 Automatic, 1 Standard, 5 Decor, 6 Decor Automatic',
    sides: "front and back; null finds that side",
    helpers: 'make its voids and walk path; true by default',
    states: 'on a rebuild: true makes them again from the motion (the default, but for a door made elsewhere), false keeps them',
  },
  'kind direction distanceFt': { direction: 'seen from the front', distanceFt: 'feet' },
  'kind hinge angleDeg opensTo': { hinge: 'seen from the front', angleDeg: '', opensTo: 'the side it swings into' },
  'kind distanceFt': { distanceFt: 'each; the leaf width when left out' },
  'group switch1 switch2 access stop doorBits': {
    switch1: 'none at [0, 0, 0]', switch2: 'none at [0, 0, 0]', access: '0 Automatic, 1 Standard, 2 Lift, 3 Hull Lift, 4 Hull, 5 Decor, 6 Decor Automatic', stop: 'the lift stop it opens onto',
    doorBits: 'added up: 1 locked at first, 2 remote from a ship, 4 from a vehicle',
  },
  'out surface roomInner ...': {
    out: 'the way out of the ship', surface: 'where people walk, from the sill outward', roomInner: "where its room void starts, inside the doorway", roomTop: "that void's top, from there outward",
    shutInner: 'where the hull void of the shut state starts, outside the door', shutTop: "that void's top, from there outward", pathPastFootFt: 'not used: 0', switches: "z ignored; they stay when left out",
    ground: 'z; where the landed ship stands by default', across: "the door's by default", group: "the doorway void's by default", laterScale: 'the scale scaleShip gives the design afterwards; 1 by default',
  },
  'inside outside': { inside: '', outside: '' },
  'hatch spec': { spec: '"along" values are coordinates on the axis the ramp runs along; a profile is [along, z] points' },
  'center width height': { center: 'on the shared wall; it stands on the floor below', width: 'feet; 3.17 by default and at least, 3.33 for a hull door', height: 'feet; 6.67 by default, at least 6.56' },
  'hull texIndex': { hull: 'roomB is a Hull part: a door out of the ship', texIndex: 'palette slot' },
  'ids spec': { spec: '' },
  'id spec': { spec: '' },
  'pieces between...': { pieces: '', between: 'the steps stored; all nine by default, fewer for a smaller ship', leave: 'keys of pieces that become Mesh parts again' },
  'piece name on modeled moves staysOpen': { modeled: 'the pose its faces are in now; landed for a new piece', moves: 'in order, as it stands landed; each carries the ones after it', staysOpen: 'a cover with a move there and back: open when landed' },
  'kind at axis angleDeg go back opens': { at: 'on the hinge line', axis: 'counterclockwise seen from the end it points to', angleDeg: '', go: 'when, 0 landed to 1 flying', back: 'when it comes back, after go', opens: 'give it back as it was' },
  'kind by go back opens': { by: 'feet', go: 'when, 0 landed to 1 flying', back: 'when it comes back, after go', opens: 'give it back as it was' },
  add: { add: 'Mesh and Hull parts, each a new piece' },
  'name offset matrix': { name: "the stop's; doors that open onto it take it as door_stop", offset: "feet from the lift's own place", matrix: 'as a turned stop reads back, in place of offset' },
  'liftId stops': { stops: 'at most 31' },

  // UVs.
  'method relax layer keepLook ...': {
    method: "'conformal' (the default), the game's 'facing' or 'face', 'edges' ('horizontal', 'vertical': only across those), 'view', 'painting' (texels of its own for every face) or 'neighbors' (carry on their texture)",
    relax: 'conformal: even out stretch; true by default',
    keepLook: "re-lay a picture's pixels so it looks the same; true by default",
    sizeFt: "feet a repeat, for the game's methods and 'view'",
    angleTolDeg: "for 'facing' and 'edges'; 2 by default",
    alignAxis: "the texture's up, for the game's methods: x, y (the default), z",
    grid: "a grid plane, for the game's methods",
    view: "for 'view'; it looks along up × right",
    density: "'painting': px per foot; 'auto' by default",
    mirror: "'painting': 'share' by default",
    role: "'painting': whose sheet",
    drag: 'conformal: move these corners first, and unwrap round them',
  },
  'corners offset rotateDeg scale pivot aspect': { corners: '', offset: '', rotateDeg: 'counter-clockwise', pivot: "the corners' middle by default" },
  'density rotate sheetPx keepLook overlaps layer': {
    density: "'uniform' (the default: even, the most that fits), 'keep' (only moved) or px per foot", rotate: 'by quarter turns; true by default',
    sheetPx: 'a new size: the longer side, or both', keepLook: "keep a picture's look; true by default", overlaps: "stacked islands: 'keep' (the default) or 'separate'", layer: '',
  },
  'islands faces': { faces: 'those uv_islands was given' },
  'kind center axis up size': {
    center: '', axis: 'the way a plane or box faces, along a cylinder, pole to pole', up: "v's way up; where a cylinder's or sphere's seam lies",
    size: 'plane, box: feet across a repeat, or [across, up]; cylinder: feet, or [repeats round, feet along]; sphere: repeats round',
  },
  'texture v repeatFt': { texture: 'a repeating one with a slot of its own, like tex-3', v: "the strip's rows, 0 to 1", repeatFt: 'feet along U' },
  'flip along': { flip: 'upside down', along: 'the way U runs; the long way by default' },
  'tileFt slot creaseDeg ...': {
    tileFt: 'feet across one repeat', slot: 'palette', creaseDeg: "neighbors within this share a chart; 30 by default", material: "'library:<name>', in place of slot",
    stagger: 'shift each chart by chance; a number is the seed', rotatable: 'with stagger: turn them too', projection: "'charts' (the default) or 'wrap' (lofted and swept shapes)",
    axis: 'wrap: along the shape', seam: 'wrap: where; underneath by default', repeats: 'wrap: round the section', evenDensity: 'wrap: split at hard creases', keepShape: 'wrap: shrink along as round',
  },
  'offset rotateDeg scale target pivot layer aspect allStates keepLook': { offset: '', rotateDeg: 'counter-clockwise', scale: '', target: "'faces' by default", pivot: "'bounds' (the default: the middle), 'each' island's own, or a UV" },
  'strips axis': { strips: "'auto' by default", axis: "the part's length by default" },
  'part state face': { face: 'a stored face' },
  'face uvs': { uvs: 'one per triangle corner, three a triangle, in order' },
  'slot imagePx marginPx': { slot: 'palette', imagePx: '512 by default', marginPx: 'between islands; 8 by default' },
  'paint colorTheme opacity shine reflectivity selfIllumination': {
    paint: "its alpha is how much it covers the texture; null clears it", colorTheme: "0 to 2 the exterior's, 3 to 5 the interior's; null clears it", opacity: '0 to 1, opaque', shine: 'how tight the highlight is', reflectivity: 'how strong it is', selfIllumination: '0 to 1, its own brightness',
  },
  'faces glow at': { glow: 'a color, 0 to 255 each, or a fade along a line or outward', at: 'only the corners at these points' },
  'faces value at': { value: 'one, or a fade along a line or outward', at: 'only the corners at these points' },
  'from to values': { from: '', to: '' },
  'center radius values': { center: '', radius: 'feet' },
  'faces system opts': { system: 'null unties', opts: '' },
  'station index layout intensity dimOwnGlow': {
    station: "for 'ftl', 'weapon', 'transporter': the station whose number they follow", index: "or the number itself; at most 4 for 'ftl'", layout: "'frame' (the default) or 'flat' (an even pulse)",
    intensity: '1 by default', dimOwnGlow: "lower the faces' own glow so it reads; true by default",
  },
  'target on layer opts': { layer: "'base' by default, or 'effect'" },

  // Textures.
  'requests keep_existing ...': {
    requests: 'each with exactly one of image and generate', keep_existing: 'leave slots in use alone; true by default', replace_slots: 'slots it may take first', pins: "slots it takes only from replace_slots; the texture list's pins by default",
    max_sheet_px: '2048 by default and at most', apply: 'false by default: only report',
  },
  'name image generate tiles faces uvRegion depth shareColours library': { generate: LIKE_APPLY,
    name: "each request's own", tiles: 'true: a slot of its own; false: packed into a shared sheet', faces: '', uvRegion: 'what the faces show now; all by default', depth: "'auto' (the default) keeps every color",
    shareColours: 'images of one group may share a palette of colors', library: 'a library texture to use instead; image is still needed',
  },
  'part face state': { part: '', face: '' },
  'faces slot material marks ...': {
    faces: '', slot: 'palette slot, 0 to 14', image_px: 'its side; 512 by default', margin_px: 'between islands; 8 by default', padding_px: 'each island grows by; 2 by default',
    translucent: 'keep alpha', layout: 'lay the faces out first; true by default, false when they are an atlas', save_png: 'write it to this file too',
  },
  'colour pattern panelFt ...': {
    generate: LIKE_APPLY,
    colour: 'one flat color, 0 to 255', pattern: "plates at the sheet's own resolution", panelFt: 'a plate; 4 by default', seed: '', tone: "the plates' color", tileFt: "feet across one repeat", tint: 'over the image',
  },
  'image generate at up normal sizeFt depthFt': { generate: LIKE_APPLY, at: 'its center', up: 'the way its top points', normal: 'the way it faces out', depthFt: 'how far in it reaches, feet; 0.5 by default' },
  'image generate library name dither repeats depth': { library: 'or a library texture, 0 to 128', name: '', repeats: 'true: a Surface, repeats across faces; false: a Picture, laid once; guessed when left out' },
  'image generate dither max_px render depth': { generate: LIKE_APPLY, max_px: '2048 by default and at most', render: 'give the stored image back too' },
  'faces texture image generate library name projection size slot dither depth': {
    texture: 'one of the list, like tex-3', library: '0 to 128', name: '', size: 'feet across one repeat; 2 by default', slot: 'palette slot; left out, Drydock finds one', dither: '',
  },
  'texture slot image generate dither depth': { generate: LIKE_APPLY, texture: 'like tex-3', slot: 'or the texture on this slot' },
  'faces textures density depth name dry_run': {
    faces: '', textures: 'or every face of these, like tex-3', density: 'px per foot; Auto when left out', depth: "1, 8 or 32; the richest of its textures' when left out", name: "'Atlas' by default", dry_run: 'only report the plan',
  },
  'dry_run max_sheet_px budget': { dry_run: 'only report the plan', max_sheet_px: '2048 by default and at most' },
  'texture picture save_png faces layer checker size': {
    texture: "in place of faces: a texture's whole UV layout at its own size, like tex-3", save_png: 'a new PNG file; an old one is never written over', layer: "'base' (the default) or 'effect'", checker: 'to judge stretch', size: 'px of the longer side; 512 by default',
  },
  'faces layer offset face_numbers': { layer: "'base' (the default) or 'effect'", offset: 'islands to skip' },
  'depth dither': { depth: "bits a pixel: 32 is full color, 'auto' 1 for two tones, else 8; as it is when left out", dither: '' },
  'from into opts': { opts: '' },
  usePicture: { usePicture: "give from's faces into's picture" },

  // Rooms.
  'name walls light at ...': {
    walls: "'plain': Drydock draws and keeps floor, walls and ceiling; 'none': a space to model in", light: '', outline: "corners about at, in place of size: [x, y], or [x, y, bulge] to bend the side after it (tan of a quarter of the arc's angle)",
    inside: "in place of at: fill the space round this point, about 3 ft over its floor (preview_room tells first). Needs walls 'none'", line: "with inside, in a hull: copy its inner faces as walls", parts: 'Room and Mesh parts that are the room; then fit_walked_space',
  },
  'room outline height piece scale with_contents replace_walked': {
    outline: "the new corners in its own frame (list_rooms): [x, y], or [x, y, bulge] to bend the side after it (tan of a quarter of the arc's angle)", with_contents: 'scale what is in it too, for looks',
  },
  'room name walls light light_pieces ...': {
    walls: 'paint lost if set to none', light: '', light_pieces: 'only these', sunlit: 'lit from outside; new room only with a window',
    turn_deg: 'gravity bend between walked parts', ceiling_glow: 'glow like walls; false leaves ceiling black',
  },
  'down at along path closed middle pieces': {
    down: "flat, out, in, floor, curve, from_curve or none (weightless; needs full-height ladder to gravity rooms)", closed: 'closed loop', middle: 'false: empty (default); true: float', pieces: 'only these',
  },
  'room how part replace_theirs edge other': {
    how: "keep_again, refit, fit_room, hold_edge, open_edge, keep_aboard, cut_out or thicken (tool_help details each)",
  },
  'parts how count step ...': {
    parts: 'part ids, each with what belongs to it. The first stays for align and a set gap', count: 'row, ring: the original too', wall: 'row: along it', axis: "the room's: x across, y forward, z up", frame: "'ship' for its axes",
  },
  'room of at stretch ...': {
    of: "wall ('p1.2'), floor/ceiling, edge ('p1.2/floor'), or hallway start/end/leg",
    whole: 'move whole wall', out: 'ft outward (negative inward)', by: 'shift [x, y, z] ft', turn_deg: "turn hallway end", bend_deg: "bend leg [side, up]; 360 closes",
    as: 'disambiguate', twin: 'both sides', try: 'only report',
  },
  'rooms count step wall ...': {
    count: 'the rooms themselves too', step: "a row: each [x, y, z] ft from the last in the first room's axes; with wall, x is right as one faces it", wall: 'a row: along it', axis: "a ring: in the first room's axes; its up when left out", sweep_deg: 'a ring: 360 when left out',
  },
  'corridor name path ...': { path: "the middle of its floor, [x, y, z] in the ship; a fourth number bends the leg to it (tan of a quarter of the arc's angle)", walls: 'for a new one' },
  'room at name facing_deg': { at: "the middle of the car's floor, just behind a wall", facing_deg: "its door: 0 the ship's +x, 90 its +y; into the room when left out", name: "its room's when left out" },
  'room link at facing outline ...': { facing: "the way in; the room's wall decides when left out", outline: "standing on the sill, y up: [x, y], or [x, y, bulge] to bend the side after it; a plain door when left out" },
  'rooms parts lights strength bounce turned dim': {
    rooms: 'names; this or parts', parts: 'ids of Room and Mesh parts', lights: "the faces that shine; those with 0.5 self-illumination or more when left out", bounce: 'light off the floor; true by default',
    turned: "in a room turned from the ship, as if upright; true by default", dim: 'also set the rooms to Dim',
  },
  'rooms parts': { rooms: 'names; this or parts', parts: 'ids of Room and Mesh parts' },
  'room contents parts': { parts: 'a room made outside Drydock: delete its own parts too, as the user chooses' },
  'part at room': { part: 'its crew spot', at: '', room: 'the middle of its floor' },
  'part at': { part: 'its crew spot', at: '' },
  'doors gear canUnlockDoors doorIs liftAt': {
    doors: "'open', 'closed' or 'stored' (as saved)", gear: "'retracted', 'extended' or 'stored'", canUnlockDoors: 'true when left out', doorIs: "by part id: { '12': 'locked' }", liftAt: "its stop, by the lift's part id",
  },
  'from to state probe all': { from: 'one of part, at and room' },
  'name from to state': { from: '{ part } or { at }', to: 'the same' },
  'part pads': { pads: "how many, or the place of each on the floor of the station's room; each takes a unit of capacitor power" },

  // Files, parts and looking.
  'path discard_changes put_notes_back': { discard_changes: "drop the open design's unsaved changes; refused without it", put_notes_back: "bring back names, rooms and notes a save outside Drydock dropped, from Drydock's copy; ask the user first" },
  'name discard_changes': { discard_changes: "drop the open design's unsaved changes; refused without it" },
  'path replace_changed without_notes': {
    path: 'left out, the file it has', replace_changed: 'save over a file another program changed; only after such a refusal, with the user told', without_notes: "save the ship without Drydock's names, rooms, layers and notes; only after such a refusal, once the user agreed",
  },
  'type group offset limit ...': {
    type: "'Room' or '5'", group: '', offset: '', limit: 'at most 500; 100 when left out', material: 'with a face on this palette slot, 0 to 14', like_part: 'that share a palette slot with this part', hidden: 'true: only these; false: only the others', locked: 'the same',
  },
  'part state facing near numbers offset limit': { state: "a door's, gear's, lift's or turret's", facing: 'only faces that look this way, within 45 degrees', near: 'nearest to this point first; left out, the largest first', numbers: 'these in full, with their outlines; at most 10', offset: '', limit: 'at most 100; 20 when left out' },
  'part from to corner at': { part: '', from: '[x, y, z]', to: '[x, y, z]', corner: '[x, y, z]', at: '[x, y, z]' },
  'shape_notes severity offset limit': { shape_notes: "add find_shape_faults' answer", severity: "only 'error', 'warning' or 'note'", offset: '', limit: 'at most 200; 40 when left out' },
  key: { key: "like '#3'" },
  'path preview format ...': {
    path: '', preview: 'only report', format: "the extension's when left out", unitsToFeet: 'feet per file unit: 3.28084 for meters, 1 for feet', upAxis: '', target: '', creaseDeg: 'for smoothing; 40 by default', orient: "'keep' by default",
    materials: 'material name to palette slot', materialAttributes: 'by material name', normals: "'smooth' by default", offset: "[x, y, z] where the file's origin lands, feet",
  },
  'references from_planes ...': {
    references: 'one a view, each a solid shape on a plain background', from_planes: 'use the shown reference planes at their own scale; the lengths may be left out', length_ft: 'nose to tail; scales side, top and bottom drawings', beam_ft: 'scales front and back drawings',
    height_ft: 'only checked', parts: "'hull' by default", save_overlays: 'a folder to write the overlays in',
  },
  'view path': { view: "'left': nose left; 'right': nose right; 'top' and 'bottom': nose up", path: 'a PNG file' },
  'library placements': { library: 'the kit library (.SoH)', placements: 'left out, the pieces are listed' },
  'id file view origin ...': {
    file: 'for a new plane, a PNG or JPEG in the project folder', view: "the plane's; 'chosen' takes u and v; left for a new one", origin: "the picture's center", u: "its right, unit length", v: 'its up, unit length, square to u',
    width_ft: 'the height follows', scale: "two points on the picture, [right, up] feet from its center, and their real distance; not with width_ft", locked: '', remove: 'with id alone; the file stays',
  },
  'id on strokes hidden locked': {
    id: 'like sketch-1; left out, a new one', on: "a reference picture (ref-1), or 'world'; needed for a new one", strokes: "all it keeps, each two points or more: [right, up] feet from the picture's center, or [x, y, z]; needed for a new one",
    hidden: '', locked: 'keeps its strokes; unlock it in the same call to change them',
  },
  'part on axis make_symmetric': { part: '', on: '', axis: "square to the plane; 'x' by default (port and starboard)", make_symmetric: 'rebuild a part whose halves differ from its kept half' },
  'quality sections': { quality: "1 to 255; the design's chosen one when left out", sections: '' },
  'volumes rebalance': { volumes: 'cubic meters, set in this order', rebalance: 'true by default' },
  'armor framework ...': { bays: 'by part id', ftl: 'by part id' },
  'slot part module dry_run': { module: "by name ('Fusion Reactor') or id", dry_run: 'only say what would change' },
  'replace': { replace: "write over a .final.SoH this session didn't write" },
  'part edges points': { edges: 'one edge, or all those round a round end: { a, b } or { near }, points in feet', points: 'or two corners [x, y, z]' },
  'prop at matrix ...': {
    prop: "'prop-1' or its name", at: "its box's bottom center; not with matrix", matrix: '4x4, row by row, in place of at', linked: 'follow the library; true by default',
    room_group: "the room its parts join, a door's front side; the one it stands in when left out", back_group: "a door's back side",
  },
  'part placed': { part: 'one placed part', placed: "a whole prop, 'placed-1'" },
  'library to': { library: "'lib-1' or its old path", to: "its new place, from this design's folder" },
  'name ids prop': { name: '', ids: 'part ids; null dissolves prop', prop: "'prop-1', to redefine or dissolve; left out, a new one" },
  'rooms name from shared': { from: "the ship's file; left out, rooms of this library" },
  'code description inputs': { code: '', description: 'names the undo step', inputs: 'files for the script, as { "ref": "refs/side.png" }' },
  'name description structure ...': {
    name: 'at most 30 characters, none of / \\ : ! | % < > &', description: 'plain text or HTML',
    structure: "Starship (1: needs an Engineer station whose FTL drive has volume), Spaceship (2: no FTL drive) or Station (4: stays in orbit)",
    streamlining: "Unstreamlined (0: 152 m/s; harmed by water and dense air), Atmospheric (1, a new ship's: 215 m/s; harmed by water), Sea Surface (2: 240 m/s; floats) or Submersible (3: 263 m/s); each step adds a tenth to the hull's mass and hits",
    landingOrientation: 'Belly (0) or Tail (1)', orbitOrientation: "a Station's: Random (0), Upright (1), Upside Down (2), Nose Down (3), Tail Down (4), Port (5) or Starboard Side Down (6)", props: "by the game's field names",
  },
  'id severity blocksFinalize ...': { id: '', severity: '', blocksFinalize: '', source: '', shownByGame: '', fix: '', parts: '', points: '' },
  'repairId problem': { repairId: "the problem's repair" },
  'ids flags': { flags: 'true sets, false clears' },
  'hidden locked': { hidden: '', locked: '' },
  'id place': { place: '' },
  'at facing': { at: "a seated one's hips, a standing one's feet", facing: "a direction, or 'screen'" },
  'screen opts': { screen: 'as renderScreen gives it', opts: '' },
  'size outline flat': { size: 'pixels', outline: '', flat: '' },
  'at facing up widthFt heightFt thicknessFt slot glow group': { at: "the middle of its back", widthFt: '', heightFt: '', thicknessFt: '', slot: 'palette', glow: '1 by default' },
  'part elements show_all': { elements: '', show_all: 'show every hidden face again' },
  'game': { game: "also list the game's own parts, by kind" },
  'op args': { args: 'in order' },
};

/** `at` as a table's key: itself, or the longest key ending in ... that it starts with. */
function finder<T>(table: Readonly<Record<string, T>>): (at: string) => T | undefined {
  const starts = Object.entries(table).filter(([k]) => k.endsWith('...')).map(([k, v]) => [k.slice(0, -3), v] as const).sort((a, b) => b[0].length - a[0].length);
  return (at) => (Object.hasOwn(table, at) ? table[at] : starts.find(([k]) => at.startsWith(k))?.[1]);
}
const saidOf = finder(SAID);
const fieldsOf = finder(FIELDS);

const PLACES = /\[(?:[a-z]+, )+[a-z]+\]/;
const isTuple = (s: JsonSchema): boolean => s.type === 'array' && s.minItems !== undefined && s.minItems === s.maxItems;
const without = (s: JsonSchema): JsonSchema => {
  const { description: _, ...rest } = s;
  // The names of a tuple's places are its type in the list's notation, not words about it.
  const places = isTuple(s) ? PLACES.exec(s.description ?? '')?.[0] : undefined;
  return places ? { ...rest, description: places } : rest;
};

/** `s` with `text` for its description, and none on its choices or its items, which `text` speaks for. */
function saying(s: JsonSchema, text: string): JsonSchema {
  if (text === LIKE_APPLY) return { type: 'object', description: text };
  if (text === KEEP_ARMS) return { ...s, description: '' };
  const places = isTuple(s) ? PLACES.exec(s.description ?? '')?.[0] : undefined;
  const arms = (s.anyOf ?? s.oneOf) as readonly JsonSchema[] | undefined;
  return {
    ...s,
    description: places && !text.startsWith('[') ? `${places} ${text}`.trimEnd() : text,
    ...(arms ? { [s.anyOf ? 'anyOf' : 'oneOf']: arms.map((a) => (a.properties ? a : a.items ? { ...without(a), items: without(a.items) } : without(a))) } : {}),
    ...(s.items && !s.items.properties ? { items: without(s.items) } : {}),
  };
}

/**
 * `schema` (its $refs already replaced) with the list's own words for the fields these tables name. `given` says whether a
 * field is one a caller fills.
 */
export function briefly(schema: JsonSchema, given: (field: JsonSchema) => boolean): JsonSchema {
  const walk = (s: JsonSchema, top: boolean): JsonSchema => {
    const out: Record<string, unknown> = { ...s };
    for (const k of ['anyOf', 'oneOf'] as const) if (s[k]) out[k] = (s[k] as readonly JsonSchema[]).map((a) => said(walk(a, false)));
    if (s.items) out.items = said(walk(s.items, false));
    if (s.additionalProperties && typeof s.additionalProperties === 'object') out.additionalProperties = said(walk(s.additionalProperties, false));
    if (s.properties) {
      const all = Object.entries(s.properties);
      const texts = fieldsOf(all.filter(([k, p]) => k !== 'make_room' && given(p)).map(([k]) => k).join(' '));
      out.properties = Object.fromEntries(all.map(([k, p]) => {
        // An edit's own argument starts with its name.
        const own = top && p.description?.startsWith(`${k}: `) ? { ...p, description: p.description.slice(k.length + 2) } : p;
        const field = walk(own, false);
        // A field whose own words are empty has them in another tool, which the tool's description names.
        const text = given(p) && p.description !== '' ? texts?.[k] : undefined;
        return [k, text === undefined ? said(field) : saying(field, text)];
      }));
    }
    return out as JsonSchema;
  };
  const said = (s: JsonSchema): JsonSchema => {
    const text = s.description === undefined ? undefined : saidOf(s.description);
    return text === undefined ? s : saying(s, text);
  };
  return walk(schema, true);
}
