// SPDX-License-Identifier: MIT
// EDIT_DOCS' rows for the interior's edits (tables.ts): a line on each, and the schema of each argument that is an object, a
// list or either of two. The names and types are the edits' own readers' (rust/src/interior, `bag!`).
import type { EditDoc, EditOp, ParamSchema as S } from './types/api';

const num = (description: string): S => ({ type: 'number', description });
const text = (description: string): S => ({ type: 'string', description });
const flag = (description: string): S => ({ type: 'boolean', description });
const one = (values: readonly (string | null)[], description: string): S => ({ enum: values, description });
const list = (items: S, description: string, more: S = {}): S => ({ type: 'array', items, ...more, description });
const either = (anyOf: readonly S[], description: string): S => ({ anyOf, description });
const orNull = (s: S, description: string): S => either([s, { type: 'null' }], description);
/** An object of these fields and no others; a name that ends in ? may be left out. */
const object = (fields: Readonly<Record<string, S>>, description: string): S => {
  const names = Object.keys(fields);
  const required = names.filter((n) => !n.endsWith('?'));
  return {
    type: 'object',
    properties: Object.fromEntries(names.map((n) => [n.replace(/\?$/, ''), fields[n]])),
    ...(required.length ? { required } : {}),
    additionalProperties: false,
    description,
  };
};
const numbers = (n: number, description: string): S => ({ type: 'array', items: { type: 'number' }, minItems: n, maxItems: n, description });
const point = (description: string): S => numbers(3, description);
const place = (description: string): S => numbers(16, `${description}: 16 numbers, a 4x4 matrix row by row, a turn and a move`);

const ROOM = either([{ type: 'string' }, { type: 'integer', minimum: 0 }], "a room's key ('room-1'), or the id of one of its parts");
const NEW_SHAPE = object({ 'walkedToo?': flag('make a walkable space made outside Drydock again in the new shape: its own is lost, so ask the user first') }, 'options');
const ROOMS = list(ROOM, 'rooms, each by its key or the id of one of its parts');
const FACES_OF = list(object({ part: { type: 'integer', minimum: 0 }, 'faces?': list({ type: 'integer', minimum: 0 }, 'face numbers; every face when left out') }, 'faces of one part'), 'faces, by part');
const BAKE_ON = either([ROOMS, FACES_OF], 'the rooms, or the faces');
const CORNERS = (description: string): S =>
  list(object({ at: numbers(2, '[x, y], feet'), 'bulge?': num('tan(angle / 4) of the arc to the next corner, over 0 turning left') }, 'a corner'), description);
const OUTLINE = { ...CORNERS('a closed outline of three corners or more, in the plane of its place'), minItems: 3 };
const OUTER = { ...OUTLINE, description: 'to the outside alone: the outline at the hull, in the same plane; the way between the two follows the hull' };
const SURFACES = object(
  { floor: one(['plain', 'none'], 'the floor'), walls: one(['plain', 'none'], 'the walls'), ceiling: one(['plain', 'none'], 'the ceiling') },
  "which surfaces Drydock draws: 'plain', or 'none' where they are modeled",
);
const SLOPE = object({ z: num('height at x = y = 0'), x: num('rise per foot of x'), y: num('rise per foot of y') }, 'a plane: z + x·X + y·Y');
const PIECES = list(
  object(
    {
      id: text("its name in the room, 'p1'"),
      outline: OUTLINE,
      floor: SLOPE,
      ceiling: either([SLOPE, object({ z: num('height at its edge'), rise: num('how much higher the middle is') }, 'a dome')], 'a plane or a dome'),
    },
    'a piece: an outline in plan, a floor and a ceiling',
  ),
  "the room's pieces, in its own frame",
);
const WAY = one(['in', 'out'], 'down toward it, or away from it');
const DOWN = either(
  [
    object({ kind: one(['flat'], 'one way'), dir: point('down, as a direction') }, 'down is one way'),
    object({ kind: one(['point'], 'a point'), at: point('the point'), to: WAY }, 'down is toward or away from a point'),
    object({ kind: one(['line'], 'a line'), at: point('a point on it'), along: point('its direction'), to: WAY }, 'down is toward or away from a line'),
    object({ kind: one(['floor'], 'the floor') }, 'down is square to the floor under each place'),
    object({ kind: one(['curve'], 'a curve'), frame: place('the frame the path lies flat in'), path: CORNERS('the path'), closed: flag('it closes on itself'), to: WAY }, 'down is toward or away from a flat path'),
  ],
  'which way is down, in the room\'s frame',
);
const RUN = object(
  {
    start: point("the floor's middle at the start"),
    legs: list(
      object({ id: text("its name, 'l1'"), to: point("the floor's middle at its end, as it lies before any roll: a roll turns the section about the section's own middle"), 'bulge?': num("tan(angle / 4) of its arc; the arc's radius must be at least half the hallway's width"), 'jog?': one([true as never], 'added by a sideways stretch'), 'facing?': numbers(2, "[x, y] of length 1: a straight leg that leans, and the way its ends face, a door's or the next leg's; leave it out for a leg that leaves square"), 'roll?': num('radians the section turns along it, on top of the legs before it; clockwise to whoever walks on') }, 'a leg'),
      'the legs, in order',
    ),
    closed: flag('the last leg ends where the first begins'),
    width: num('feet'),
    height: num('feet'),
    'down?': DOWN,
  },
  "a hallway's path",
);
const FIT = object(
  { headroomFt: num('least headroom'), maxSlopeDeg: num('steepest floor'), insetFt: num('feet in from the walls'), floorFt: num('most error of the floor'), sideFt: num('most error of the sides'), maxFaces: num('most faces') },
  'how close the fit is (FIT_DEFAULTS)',
);
const IDS = list({ type: 'integer', minimum: 0 }, 'part ids');
const SPACE = either(
  [
    object({ kind: one(['pieces'], 'drawn'), pieces: PIECES }, 'drawn pieces'),
    object({ kind: one(['run'], 'a hallway'), run: RUN }, "a hallway's path"),
    object({ kind: one(['parts'], 'a model'), ids: IDS }, 'a model as it is'),
    object({ kind: one(['hull'], "the hull's inside"), ids: IDS, at: point("a place inside it, in the room's frame") }, "the hull's own inside"),
    object({ kind: one(['filled'], "a hull part's inside"), of: IDS, insetFt: num('how far people stay from the hull, 0 or more') }, "all of a hull part's inside, for walked alone; makeRoom's { inside } makes it"),
    object({ kind: one(['fit'], 'a fit'), of: IDS, options: FIT, pieces: PIECES }, 'a space fitted to a model; pieces may be empty'),
  ],
  'a space',
);
const INSET = num('how far people stay from the hull, from 0 to what there is room for; left out, 2.35 ft, and less in a part under 6.7 ft wide');
const SHAPE = either(
  [
    object({ starter: one(['box', 'round', 'dome', 'ball'], 'its form'), size: point('[x, y, height], feet'), 'frame?': place('room to ship') }, 'a simple room of a size'),
    object({ seen: SPACE, 'walked?': either([SPACE, one(['seen', null], "'seen': the same space; null: nobody goes in")], 'where people can be'), 'frame?': place('room to ship') }, 'a space of any form'),
    object({ inside: { type: 'integer', minimum: 0, description: "the hull part's id" }, 'at?': point('a place in the ship inside it, for a part with several insides'), 'insetFt?': INSET, 'frame?': place('room to ship') }, "all of a hull part's inside: no gravity and no surfaces unless opts gives them"),
    object({ box: list(point('[x, y, z]'), '[min, max], feet', { minItems: 2, maxItems: 2 }) }, 'a box in the ship'),
    object(
      {
        footprint: list(numbers(2, '[x, y]'), 'its corners in plan', { minItems: 3 }),
        floor: num("the floor's height"),
        ceiling: either([{ type: 'number' }, object({ z: num('height at x = y = 0'), slopeX: num('rise per foot of x'), slopeY: num('rise per foot of y') }, 'a sloped plane')], "the ceiling's height, or a sloped plane"),
      },
      'an outline in the ship',
    ),
  ],
  "the room's shape",
);
const NOTE = object({ text: text('the note'), 'pictures?': list({ type: 'string' }, 'reference picture ids') }, 'a note for whoever builds the room');
const SOME = orNull(list({ type: 'string' }, 'piece names'), 'the pieces it covers; null for all of them');
const GRAVITY = list(
  object({ mode: one(['on', 'none'], "gravity, or 'none'"), down: DOWN, middle: one(['nobody', 'weightless'], 'who can be in the middle, where all downs meet'), pieces: SOME, 'turnDeg?': num('the most two neighboring parts differ in down') }, 'an area'),
  'areas of gravity; the first covers what the others leave',
);
const LIGHT = list(
  object({ group: text("the light's group"), light: one(['Bright', 'Dim', 'Dark'], 'its light when the ship starts'), sunlit: flag('the suns reach it'), pieces: SOME }, 'an area'),
  'areas of light; the first covers what the others leave',
);
const OWN_PICTURES = flag("floor and ceiling show pictures of their own, two of the ship's slots; false: what the walls show");
const FLAT_COLOR = flag('walls, floor and ceiling show one flat color and no texture, and take no slot');
const ROOM_FIELDS = {
  'ownPictures?': OWN_PICTURES,
  'flatColor?': FLAT_COLOR,
  'crew?': flag('crew use it'),
  'access?': { type: 'integer', minimum: 0, maximum: 255, description: "who can use what is stored here: the game's number" },
  'sight?': flag('it blocks sight where its walls are none'),
  'corridor?': flag('it is a hallway'),
  'crawl?': flag('a crawlspace: its low ceiling is meant'),
};
const GRAVITY_HEIGHT = either([one(['jump-out', 'full'], "'jump-out': the largest player can jump out of it; 'full': up to the top of its room"), num('feet, over 0')], "how high a platform's gravity goes");
const PLATFORM = object(
  { in: ROOM, 'gravityHeight?': GRAVITY_HEIGHT, 'whole?': flag("from wall to wall of its room, at the height of the shape's frame"), 'joint?': text('a joint of its room that opens onto it from now on'), 'walkedToo?': flag('make a walkable space of the room that was made outside Drydock again, with the platform cut out of it: ask the user first') },
  'it is a platform: a floor in another room with a gravity of its own',
);
const BOX = object({ min: point('least corner'), max: point('greatest corner') }, 'a rough area');
const FOOT = object({ room: ROOM, at: point("a point on the room's floor, in the ship") }, 'a foot of the steps');
const DOOR = either([{ type: 'integer', minimum: 0 }, { type: 'object' }], "the id of a door that is there already, or makeDoor's options to make one");
const DOOR_OR_NONE = either([{ type: 'integer', minimum: 0 }, { type: 'object' }, { type: 'string', enum: ['none'] }], "the id of a door that is there already, makeDoor's options to make one, or 'none' to take the door out and leave the opening");
const STOPS = list(
  object({ room: ROOM, at: place("the middle of the car's floor there, +z up in the car and +x out of its door"), 'name?': text("its name in the lift's menu; left out, its room's"), 'outline?': OUTLINE }, 'a stop'),
  'two stops or more, 31 at most',
  { minItems: 2, maxItems: 31 },
);

const ON = either(
  [
    object({ part: { type: 'integer', minimum: 0, description: "the part's id" }, face: { type: 'integer', minimum: 0, description: 'the number of the face' }, at: point('where the middle of the base goes, in the ship') }, 'a place on a face'),
    object({ room: ROOM, side: text("'floor', 'ceiling' or a wall's key like 'p1.2'"), 'at?': point("a place in the ship to look from in place of the things' own middle") }, "a room's side: what is under, over or nearest them"),
  ],
  'the surface',
);
const AXES = one(['room', 'ship'], "whose axes: the room's, z its up, or the ship's; the room's when left out");
type InteriorOp = Extract<
  EditOp,
  | 'makeRoom' | 'reshapeRoom' | 'setRoom' | 'removeRoom' | 'letDrydockKeep' | 'setRoomEdge' | 'setPlayers' | 'refitWalked' | 'fitRoomToWalked' | 'regenerateInnerWalls' | 'detachRoomPart' | 'setPartRoom' | 'syncRoomGroups' | 'moveRooms' | 'resizeRoom' | 'moveWalls' | 'scaleRoom' | 'splitRoom' | 'mergeRooms' | 'pairRooms' | 'unpairRooms' | 'keepInside'
  | 'adoptRoom' | 'addCorridor' | 'editCorridor' | 'findAnotherWay'
  | 'layBarrierFloor' | 'addRoomLink' | 'setRoomLink' | 'removeRoomLink' | 'closeGap' | 'addLiftLink' | 'setLiftLink' | 'addSteps' | 'markEntrance' | 'unmarkEntrance' | 'addEntrance' | 'addUse'
  | 'attachUse' | 'berthHere' | 'setSolid' | 'keepAboard' | 'layCrewPaths' | 'keepCrewPaths' | 'placeOn' | 'arrayContents' | 'mirrorContents' | 'alignContents' | 'spaceContents' | 'saveRoom' | 'placeRoom' | 'setPropFoot'
  | 'bakeRoomLight' | 'clearBakedLight' | 'applyDimFixes' | 'removeDimFix'
>;

export const INTERIOR_DOCS: Readonly<Record<InteriorOp, EditDoc>> = {
  makeRoom: {
    summary: 'Adds a room Drydock keeps track of, with its walls, floor, ceiling and hidden parts. They follow when the room changes.',
    params: {
      shape: SHAPE,
      opts: object(
        {
          'name?': text('its name, different from every other room\'s'),
          'surfaces?': SURFACES,
          'light?': one(['Bright', 'Dim', 'Dark'], "its light when the ship starts; 'Bright' when left out"),
          'sunlit?': flag('the suns reach it; left out, only while it has a window to the outside'),
          'gravity?': GRAVITY,
          ...ROOM_FIELDS,
          'note?': NOTE,
          'line?': flag("with the hull's own inside as the space: copy the hull's inner faces as its walls"),
          'twin?': flag("make it on the ship's other side too, as its twin: what is done to one is done to the other"),
          'atHull?': one(['whole', 'cut', 'trim'], "how the room meets crossing hulls: 'whole' (default), 'cut' (boolean-subtract from hulls), or 'trim' (clip room surfaces to hull)"),
          'platform?': PLATFORM,
        },
        'what it has besides its shape',
      ),
    },
  },
  reshapeRoom: { summary: 'Gives a room another shape. What was changed by hand stays, and paint is carried over.', params: { room: ROOM, shape: SHAPE, opts: NEW_SHAPE } },
  setRoom: {
    summary: "Changes a room's name, surfaces, light, gravity, crew use, access, sight, note or which parts belong to it. What is left out stays; lists are given whole.",
    params: {
      room: ROOM,
      patch: object(
        {
          'name?': text('its name'),
          'surfaces?': SURFACES,
          'light?': LIGHT,
          'gravity?': GRAVITY,
          ...ROOM_FIELDS,
          'note?': orNull(NOTE, 'a note, or null to take it away'),
          'ceilingGlows?': flag("its plain ceiling glows as a new room's does, or not at all"),
          'atHull?': one(['whole', 'cut', 'trim'], "how the room meets crossing hulls: 'whole', 'cut' (boolean-subtract from hulls), or 'trim' (clip room surfaces to hull)"),
          'gravityHeight?': GRAVITY_HEIGHT,
          'innerWalls?': flag("a room from a hull part has walls of its own, copied from the hull's inner faces, or none"),
          'insetFt?': INSET,
          'belongs?': object({ 'add?': IDS, 'remove?': IDS }, 'parts that move with the room, and parts that don\'t, where the rules have it wrong'),
        },
        'what to change',
      ),
    },
  },
  removeRoom: {
    summary: 'Deletes a room and the parts Drydock keeps for it. Its doors and hallways stay as gaps. The parts of a room made elsewhere stay, and it is listed as found again, unless parts is true.',
    params: { room: ROOM, opts: object({ 'contents?': flag('delete what stands in it too'), 'parts?': flag('delete the parts it is made of too, whoever made them: walkable space, walls and light, but not what another room uses') }, 'options') },
  },
  letDrydockKeep: { summary: 'Hands a hidden part or surface that was changed or deleted by hand back to Drydock, which makes it again. ownedStates lists them.', params: {} },
  setRoomEdge: { summary: "Leaves an edge of a room open on purpose, or has Drydock put a barrier there again. roomEdges gives the edges' keys; 'all' is every one.", params: { room: ROOM, open: flag('true: people may fall out here') } },
  setPlayers: { summary: "Says how large the ship's players are. New rooms, doors and desks are sized by it; those that are there stay.", params: { players: { type: 'object', description: "Eye heights in feet, 0.5 to 7.5: { eyeFt, largestEyeFt }, and largestMiddleFt, how high the largest one's middle is over the floor. An empty object: the default human." } } },
  refitWalked: { summary: "Makes a room's walkable space again to fit the room, in place of one changed by hand.", params: { room: ROOM } },
  fitRoomToWalked: { summary: "Makes the room fit its own walkable space: the room's outline is read from the walked parts again, which stay as they are.", params: { room: ROOM } },
  regenerateInnerWalls: {
    summary: "Copies a room's inner wall mesh from its linked or enclosing closed Hull part. Keeps drawn rooms' shape intact and resets ownership to Auto.",
    params: { room: ROOM, opts: object({ 'hull?': { type: 'integer', minimum: 0, description: 'source closed Hull part for non-Hull rooms' } }, 'options') },
  },
  detachRoomPart: {
    summary: "Marks a room-managed child part as Custom so Drydock stops overwriting it, while keeping its room lighting group.",
    params: { room: ROOM, part: { type: 'integer', minimum: 0, description: 'managed child part id' } },
  },
  setPartRoom: {
    summary: "Moves eligible parts into another room (updating lighting group and belongs) or clears them to exterior with null. Refuses Hull, RoomVoid, and Room markers.",
    params: { ids: list({ type: 'integer', minimum: 0 }, 'part ids to reassign'), room: orNull(ROOM, 'target room, or null for exterior') },
  },
  syncRoomGroups: {
    summary: "Aligns every part in a room to one game group (preserving #osd/#osm mod tags), reclaiming the room's name when nothing outside uses it.",
    params: { room: ROOM },
  },
  moveRooms: {
    summary: 'Moves or turns rooms with everything in them. Hallways to other rooms stretch, and a joint that can\'t follow becomes a gap.',
    params: { rooms: ROOMS, matrix: place('the move, in the ship') },
  },
  resizeRoom: { summary: "Moves one side of a room, with what stands by it: side is 'floor', 'ceiling' or a wall's key like 'p1.2', and byFt is outward.", params: { room: ROOM, opts: NEW_SHAPE } },
  moveWalls: {
    summary: 'Moves sides of several rooms in one step. A door in a wall that two of them share stays a door and goes along. One side that can\'t move stops them all.',
    params: {
      moves: list(object({ room: ROOM, side: text("'floor', 'ceiling' or a wall's key like 'p1.2'"), byFt: num('how far outward, in feet; inward under 0') }, 'one side of one room'), 'the sides to move'),
      opts: NEW_SHAPE,
    },
  },
  scaleRoom: {
    summary: 'Scales a modeled room and its walkable space. What stands in it keeps its size.',
    params: { room: ROOM, by: point('[x, y, z] factors'), opts: object({ 'contents?': flag('scale what is in it too, for a room for looks only') }, 'options') },
  },
  splitRoom: { summary: 'Splits a room in two along a line across its plan. Each half keeps what is in it.', params: { room: ROOM, cut: list(numbers(2, '[x, y]'), "the line's points in the room's own frame", { minItems: 2 }) } },
  mergeRooms: { summary: 'Makes several rooms one, in the first one\'s frame.', params: { rooms: ROOMS } },
  pairRooms: { summary: "Makes two rooms twins across the ship's middle: what is done to one is done to the other. They have to be each other's mirror image; makeRoom with twin makes both.", params: { a: ROOM, b: ROOM } },
  unpairRooms: { summary: 'Lets go of a room\'s twin. Both rooms stay as they are and no longer follow each other.', params: { room: ROOM } },
  keepInside: { summary: 'Cuts one room out of another and keeps the cut as either moves. Without an outer room, the hole it was in closes.', params: { inner: ROOM, outer: ROOM } },
  adoptRoom: {
    summary: 'Has Drydock keep track of a room it found in the ship (roomList). Its parts stay as they are.',
    params: { opts: object({ 'name?': text('its name'), 'split?': flag('a room for each part, in place of one for them all'), 'corridor?': flag('it is a hallway') }, 'options') },
  },
  addCorridor: {
    summary: 'Adds a hallway: drawn leg by leg, or from one room to another. Each end that meets a room is open into it, whole, with no door.',
    params: {
      spec: either(
        [
          object({ run: RUN, 'frame?': place("the frame the run is in; left out, the ship's"), 'name?': text('its name'), 'surfaces?': SURFACES, 'ownPictures?': OWN_PICTURES, 'flatColor?': FLAT_COLOR }, 'drawn'),
          object(
            {
              join: list(place("a doorway's place, the middle of its sill, +z toward its room"), 'the two doorways', { minItems: 2, maxItems: 2 }),
              rooms: { ...ROOMS, minItems: 2, maxItems: 2 },
              'outline?': OUTLINE,
              'width?': num('feet'),
              'height?': num('feet'),
              'name?': text('its name'),
              'surfaces?': SURFACES, 'ownPictures?': OWN_PICTURES, 'flatColor?': FLAT_COLOR,
            },
            'between two rooms',
          ),
        ],
        'the hallway',
      ),
    },
  },
  editCorridor: { summary: 'Gives a hallway another path: a leg bent, sloped or rolled. Its side doors keep their places along their legs.', params: { room: ROOM, run: RUN, opts: NEW_SHAPE } },
  findAnotherWay: { summary: 'Lays a hallway that is a gap again, round what is in its way.', params: {} },
  layBarrierFloor: { summary: 'Lays a barrier between two rooms one over the other, where the floor is so thin that the game sees through it.', params: { lower: ROOM, upper: ROOM } },
  addRoomLink: {
    summary: 'Joins two rooms, or a room and the outside, by a door, an opening or a window: cuts the walls and adds the hidden parts it needs.',
    params: {
      spec: object(
        {
          kind: one(['door', 'opening', 'window'], 'what it is'),
          from: ROOM,
          to: either([ROOM, one(['outside'], 'outside the ship')], 'the other room, or outside'),
          at: place("the outline's plane in the ship, +z toward the first room"),
          outline: OUTLINE,
          'door?': DOOR,
          'crew?': flag('crew use it'), 'outer?': OUTER,
          'hold?': flag('an opening to space only: a barrier keeps people from going over its rim; left out, the rim is open'),
        },
        'the joint',
      ),
    },
  },
  setRoomLink: {
    summary: 'Moves or changes a door, opening or window. The old hole closes and the new one is cut.',
    params: { patch: object({ 'at?': place("the outline's plane in the ship"), 'outline?': OUTLINE, 'door?': DOOR_OR_NONE, 'crew?': flag('crew use it'), 'outer?': OUTER, 'hold?': flag('an opening to space only: true puts a barrier at its rim, false takes it away; left out, the rim stays as it is') }, 'what to change') },
  },
  removeRoomLink: { summary: 'Deletes any link between rooms, with the parts Drydock keeps for it, and closes the hole in the wall.', params: {} },
  closeGap: { summary: 'Joins the two sides of a gap again, when they meet.', params: {} },
  addLiftLink: {
    summary: 'Adds a lift between rooms: its car, and at each stop a door and what the game needs. It is for players unless crew is true.',
    params: {
      spec: object(
        {
          stops: STOPS,
          'size?': point("the car's inside, [width, depth, height]"),
          'car?': object({ room: ROOM, piece: text("the piece's name") }, "a piece of a room's floor that is the car"),
          'crew?': flag('crew ride it'),
          'name?': text('its name'),
        },
        'the lift',
      ),
    },
  },
  setLiftLink: { summary: "Changes a lift's stops or size, or whether crew ride it.", params: { patch: object({ 'stops?': STOPS, 'size?': point("the car's inside"), 'crew?': flag('crew ride it') }, 'what to change') } },
  addSteps: {
    summary: 'Adds a ladder, stairs or a slope between two floors, of two rooms or of one.',
    params: { spec: object({ kind: one(['ladder', 'stairs', 'slope'], 'which'), from: FOOT, to: FOOT, 'width?': num('feet'), 'riser?': num('the highest step, feet') }, 'the steps') },
  },
  markEntrance: {
    summary: 'Marks where an entrance to the ship will be. It adds no parts until addEntrance builds it.',
    params: { room: ROOM, at: place('the middle of the opening, +z into the ship'), size: numbers(2, '[width, height], feet') },
  },
  unmarkEntrance: { summary: "Takes an entrance's mark away.", params: {} },
  addEntrance: {
    summary: 'Builds an entrance: a door in the hull with its hidden parts, and the way down to the ground.',
    params: {
      spec: either(
        [object({ link: text("a marked entrance's key") }, 'a marked entrance'), object({ room: ROOM, at: place('its sill, +z into the ship'), outline: OUTLINE }, 'a new one')],
        'the entrance',
      ),
      down: object(
        {
          by: one(['none', 'ladder', 'ramp', 'stairs'], 'how people get down'),
          'width?': num('feet'),
          'withGear?': flag('it is there only while the landing gear is down'),
          'hangar?': object({ 'remoteVehicle?': flag('vehicles can open it too') }, 'make it a door that ships can open'),
        },
        'the way down',
      ),
    },
  },
  addUse: {
    summary: 'Adds what a room is for: a station, screen, seat, berth, post, parking spot, launcher or runway.',
    params: {
      room: ROOM,
      spec: object(
        {
          kind: one(['station', 'screen', 'seat', 'berth', 'post', 'parking', 'launcher', 'runway'], 'what it is'),
          'type?': either([{ type: 'string' }, { type: 'integer' }], "the part type, by name ('StationHelm') or number, where the kind has several"),
          'at?': place('its place in the ship, +z the way it faces'),
          'attachTo?': { type: 'integer', minimum: 0, description: 'a part it stands on and moves with' },
          'place?': object(
            { at: point('where they are'), facing: point('the direction they face'), posture: one(['Sit', 'Sit Swivel 3D', 'Sit Stationary', 'Stand', 'Stand Stationary'], 'how') },
            'the one who uses it, in place of at',
          ),
          'desk?': one(['block'], 'for a station: a plain desk under its screen, which it is attached to'),
          'seat?': one(['block'], 'for a station whose operator sits: a plain seat under them'),
          'module?': { type: 'integer', minimum: 0, description: 'for a station: the catalog number of what it works' },
        },
        'what to add',
      ),
    },
  },
  attachUse: { summary: 'Has a station, screen, seat or berth move with the part it stands on. Without that part, it stays where it is from then on.', params: { to: { type: 'integer', minimum: 0, description: 'the part it stands on' } } },
  berthHere: { summary: "Puts a berth where a station's operator sits or stands, so its crew member starts there.", params: {} },
  setSolid: { summary: "Sets how objects meet people: how is 'through' (they walk through), 'block' (a box stops them) or 'shape' (its shape does).", params: {} },
  keepAboard: { summary: 'Puts an unseen shell round a room that people can leave the ship from, open at its doors and ladders.', params: { room: ROOM } },
  layCrewPaths: {
    summary: "Lays the crew's paths through the rooms they use, with few and long legs. Paths laid by hand stay.",
    params: { opts: object({ 'rooms?': ROOMS, 'replace?': flag("lay all of Drydock's paths anew, not only those that no longer pass") }, 'options') },
  },
  keepCrewPaths: {
    summary: "Sets whether the ship's crew paths are laid again when a room changes. They are, unless this turned it off. It lays and removes no path itself.",
    params: { on: flag('lay them again after a change') },
  },
  placeOn: {
    summary: 'Puts things on a floor, wall, ceiling or another thing, base on it, heading (floor) or up (wall) kept, with what belongs to them.',
    params: { on: ON, opts: object({ 'keepTurn?': flag('move them and turn nothing') }, 'options') },
  },
  arrayContents: {
    summary: 'Copies things in a row or a ring, with what belongs to them. The first copy is the things themselves.',
    params: {
      spec: either(
        [
          object({ line: object({ count: num('how many in all'), step: point('from one to the next; with along: x right as one faces the wall, y into it, z up') }, 'a row'), 'frame?': AXES, 'along?': ON }, 'a row, along a wall if one is given'),
          object(
            {
              radial: object({ count: num('how many in all'), 'axis?': either([one(['x', 'y', 'z'], 'an axis'), point('a direction')], "what it turns about; z when left out"), through: point("the ring's middle, in the ship"), 'sweepDeg?': num('the angle they spread over; 360 when left out') }, 'a ring'),
              'frame?': AXES,
            },
            'a ring',
          ),
        ],
        'a row or a ring',
      ),
    },
  },
  mirrorContents: {
    summary: 'Flips things across a plane, with what belongs to them. It makes no copy.',
    params: { plane: either([object({ at: point('a point on it'), normal: point('the direction square to it') }, 'a plane in the ship'), object({ room: ROOM, axis: one(['x', 'y'], "the room's axis it is square to") }, 'through the middle of a room')], 'the plane') },
  },
  alignContents: {
    summary: "Lines things up along an axis: to is 'min', 'mid' or 'max'. The thing with part ref stays, or the first named.",
    params: { ref: { type: 'integer', minimum: 0, description: 'a part of the thing that stays' }, frame: AXES },
  },
  spaceContents: {
    summary: 'Makes the gaps between things equal along an axis. The two at the ends stay; with gapFt, the first named does.',
    params: { opts: object({ 'gapFt?': num('the gap, feet'), 'frame?': AXES }, 'options') },
  },
  saveRoom: {
    summary: 'Sent to a prop library: saves one room or several, with the doors between them and what stands in them, as a prop to place again.',
    params: {
      rooms: either([ROOM, ROOMS], 'the room, or the rooms'),
      opts: object(
        {
          'shared?': list(text('a name'), 'names every copy keeps as they are'),
          'prop?': text('the key of the saved room to update'),
          'from?': { type: 'object', description: 'the ship the rooms are in, { design, companion }; it holds bytes, so JSON cannot carry it' },
        },
        'options',
      ),
    },
  },
  placeRoom: {
    summary: 'Places a saved room from a prop library. It gets names of its own, and its hidden parts are made where it stands.',
    params: {
      lib: { type: 'object', description: 'the prop library: { design, companion, path }; it holds bytes, so JSON cannot carry it' },
      opts: object({ 'name?': text('its name here'), 'linked?': flag('false: it follows no library') }, 'options'),
    },
  },
  setPropFoot: {
    summary: 'In a prop library: where a prop stands on what is under it.',
    params: { foot: orNull(place("in the prop's own frame, +z up out of its base"), 'its foot, or null for the box round it') },
  },
  bakeRoomLight: {
    summary: "Bakes the light of shining faces into the corner glow of a room, in place of the last bake. A room whose down is not the ship's also gets the light it lacks.",
    params: {
      on: BAKE_ON,
      opts: object(
        {
          'lights?': FACES_OF, 'strength?': num('how strong the lights are, 0 to 10; 1 when left out'), 'bounce?': flag('some light off the floor; on when left out'),
          'dim?': flag('also set the rooms to Dim; off when left out'), 'turned?': flag("the light for a room whose down is not the ship's; on when left out"),
        },
        'how to bake',
      ),
    },
  },
  clearBakedLight: { summary: 'Takes baked room light off again. Glow painted since stays.', params: { on: BAKE_ON } },
  applyDimFixes: { summary: 'Keeps the windows and seats of a Dim room bright: makes the fixes that dimFixes lists, by key.', params: { room: ROOM, keys: list({ type: 'string' }, "the fixes' keys", { minItems: 1 }) } },
  removeDimFix: { summary: 'Takes a fix of a Dim room away. Everything it changed is as before.', params: { room: ROOM, key: text("the fix's key") } },
};
