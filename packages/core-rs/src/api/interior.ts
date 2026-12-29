// SPDX-License-Identifier: MIT
// The interior: rooms, floors, joints, corridors, lifts, entrances and crew paths. Its edits, each a builder that makes
// `{ op, args }` and changes nothing, then its questions, which Rust answers (rust/src/api/interior.rs). Rust alone has them.
//
// A room is given by its key ('room-1') or by the id of any of its parts. Feet; a matrix is 16 numbers, row by row, and one
// that places something is a turn and a move, never a scale. Nothing here refuses because a design is unwise: the answer's
// notes say what will happen. A refusal ends with "Nothing was changed."
//
// A preview of an edit is the edit itself on a trial (`op('trial.make')` for a host, applyEdit for a script that has no
// companion to keep): shown, and dropped. No drag needs a function of its own.
import { ask } from './core';
import { edit } from './plain';
import { PART_REFERENCE } from './tables';
import type { Box, Companion, Design, DesignState, Edit, Face, LibraryInput, Mat4, OwnedJob, Problem, ProblemCauses, Run, Vec2, Vec3 } from './types/api';
import type {
  AdoptRoomOptions, FireFrom, FiringPoint, PlatformHeight, PlayerSizes, RoomSpaceAs, BakeOn, BakeRoomLightOptions, BakeStep, BayCraft, BayFit, BayTry, BerthReach, Contact, ContentsArray, ContentsFrame, ContentsSurface, CorridorSpec,
  ShipRoute, DimFix, EntranceDrop, EntranceSpec, FacesOfPart, FitAsk, FitResult, FitStep, FollowPlan, GameLoad,
  LayPathsOptions, LiftDependents, LiftLinkPatch, LiftLinkSpec, LoadOf, MakeRoomOptions, MirrorPlane, NewShapeOptions, PathScore, PlaceOnOptions,
  PlaceRoomOptions, RegenerateInnerWallsOptions, RemoveRoomOptions, RoomCopy, RoomCost, RoomDoes, RoomEdge, RoomLinkPatch, RoomLinkSpec, RoomMove, RoomPart, RoomPatch, RoomPlaced,
  RoomFloor, RoomProposal, RoomRef, RoomRow, RoomShape, RoomSide, RoomSurfaces, SavedRoom, SaveRoomOptions, ScaleRoomOptions, SnapPoint, Solidity, SpaceOptions,
  StepsSpec, UseSpec, VoidTrouble, WallAt, WallMove, WayDown, } from './types/interior';

// ------------------------------------------------------------------ edits: rooms

/**
 * Edit makeRoom(shape, opts?): adds a room Drydock keeps track of, in one step: its record, its plain surfaces and its hidden parts. They are made again whenever the room changes, but for those somebody has
 * changed by hand. Its shape is a starter ({ starter: 'box', size, frame }), a space of any form ({ seen, walked?, frame? }),
 * all of the inside of a hull part ({ inside: part, at?, insetFt? }), which has no gravity and no surfaces unless `opts` gives them,
 * or a box or footprint in the ship, as addRoom takes it. With `platform` it is a floor in another room with a gravity of
 * its own: `{ platform: { in: 'room-1', gravityHeight: 'jump-out' } }`. addRoom adds the same parts and keeps no record.
 */
export function makeRoom(shape: RoomShape, opts?: MakeRoomOptions): Edit {
  return edit('makeRoom', shape, opts);
}

/** Edit reshapeRoom(room, shape, opts?): gives a room another shape. What was changed by hand stays, and paint is carried over. A walked space made outside Drydock stays too, unless `walkedToo`. */
export function reshapeRoom(room: RoomRef, shape: RoomShape, opts?: NewShapeOptions): Edit {
  return edit('reshapeRoom', room, shape, opts);
}

/** Edit setRoom(room, patch): changes a room's name, surfaces, light, gravity, crew use, access, sight, note or which parts belong to it, how high a platform's gravity goes, whether a room from a hull part has inner walls, or how far people stay from the hull in it. What is left out stays; lists are given whole. */
export function setRoom(room: RoomRef, patch: RoomPatch): Edit {
  return edit('setRoom', room, patch);
}

/** Edit removeRoom(room, opts?): deletes a room with the parts Drydock keeps for it, with `contents` what stands in it, and with `parts` its own parts whoever made them. Its links become gaps, and a room it was cut out of closes again. */
export function removeRoom(room: RoomRef, opts?: RemoveRoomOptions): Edit {
  return edit('removeRoom', room, opts);
}

/** Edit letDrydockKeep(owner, job, key): hands a part or surface changed or deleted by hand back to Drydock, which makes it again. `owner` is a room's or link's key; ownedStates gives each one's job and key. */
export function letDrydockKeep(owner: string, job: OwnedJob, key: string): Edit {
  return edit('letDrydockKeep', owner, job, key);
}

/** Edit setRoomEdge(room, edge, open): leaves an edge of a room open on purpose, or has Drydock hold people there again. `edge` is a key of roomEdges, such as 'p1.3', or 'all'. */
export function setRoomEdge(room: RoomRef, edge: string, open: boolean): Edit {
  return edit('setRoomEdge', room, edge, open);
}

/**
 * Edit fitRoomToWalked(room): the other way out of room-outgrown ("Make the room fit it"). The room's outline is read again from the walked
 * parts there are, which stay as they are and are the user's.
 */
export function fitRoomToWalked(room: RoomRef): Edit {
  return edit('fitRoomToWalked', room);
}

/** Edit setPlayers(players): the eye heights the ship is made for, `eyeFt` and of the largest `largestEyeFt`, 0.5 to 7.5 ft, and how high the middle of the largest is over the floor, `largestMiddleFt`, from a character file; {}: the game's default human. Rooms that are there stay as they are, but for platforms that a jump leaves. */
export function setPlayers(players: PlayerSizes): Edit {
  return edit('setPlayers', players);
}
/** Edit refitWalked(room): makes a room's walked space again from its record, in place of one changed by hand. */
export function refitWalked(room: RoomRef): Edit {
  return edit('refitWalked', room);
}

/** Edit regenerateInnerWalls(room, opts?): copies a room's inner wall mesh from its linked or enclosing closed Hull part. */
export function regenerateInnerWalls(room: RoomRef, opts?: RegenerateInnerWallsOptions): Edit {
  return edit('regenerateInnerWalls', room, opts);
}

/** Edit detachRoomPart(room, part): marks a managed child part as Custom while keeping its room lighting group. */
export function detachRoomPart(room: RoomRef, part: number): Edit {
  return edit('detachRoomPart', room, part);
}

/** Edit setPartRoom(ids, room): reassigns eligible parts to a room (or null for exterior), updating lighting group and belongs. */
export function setPartRoom(ids: readonly number[], room: RoomRef | null): Edit {
  return { op: 'setPartRoom', args: [ids, room] };
}

/** Edit syncRoomGroups(room): aligns every part in a room to one game group (preserving #osd/#osm mod tags), reclaiming the room's name when free. */
export function syncRoomGroups(room: RoomRef): Edit {
  return edit('syncRoomGroups', room);
}

/**
 * Edit moveRooms(rooms, matrix): moves or turns rooms as one, in the ship, with everything in them and the links between them.
 * Corridors that leave the group stretch, and a link that can't follow becomes a gap (planFollow tells which before). A room
 * that is the hull's own inside can't move.
 */
export function moveRooms(rooms: readonly RoomRef[], matrix: Mat4): Edit {
  return edit('moveRooms', rooms, matrix);
}

/** Edit resizeRoom(room, side, byFt, opts?): moves one side of a room outward (inward under 0) with what stands by it. `side` is 'floor', 'ceiling' or a wall's key, such as 'p1.2'. Nothing is scaled. A walked space made outside Drydock stays as it is, unless `walkedToo`. */
export function resizeRoom(room: RoomRef, side: string, byFt: number, opts?: NewShapeOptions): Edit {
  return edit('resizeRoom', room, side, byFt, opts);
}

/** Edit moveWalls(moves, opts?): moves sides of several rooms in one go, each outward by its own `byFt`. Doors in a wall that two of them share stay doors and go along. One that can't move stops all of it. A walked space made outside Drydock stays as it is, unless `walkedToo`. */
export function moveWalls(moves: readonly WallMove[], opts?: NewShapeOptions): Edit {
  return edit('moveWalls', moves, opts);
}

/** Edit scaleRoom(room, by, opts?): scales a modeled room and its walked space by [x, y, z]. What stands in it keeps its size, but for a room for looks only with `contents`. */
export function scaleRoom(room: RoomRef, by: Vec3, opts?: ScaleRoomOptions): Edit {
  return edit('scaleRoom', room, by, opts);
}

/** Edit splitRoom(room, cut): splits a room in two along a line across its plan, its points in the room's own frame. Each half keeps what is in it. */
export function splitRoom(room: RoomRef, cut: readonly Vec2[]): Edit {
  return edit('splitRoom', room, cut);
}

/** Edit mergeRooms(rooms, name?): makes several rooms one, in the first one's frame. */
export function mergeRooms(rooms: readonly RoomRef[], name?: string): Edit {
  return edit('mergeRooms', rooms, name);
}

/** Edit pairRooms(a, b): makes two rooms twins across the ship's middle, each the other's mirror image. What is done to one is done to the other. makeRoom with `twin` makes both at once. */
export function pairRooms(a: RoomRef, b: RoomRef): Edit {
  return edit('pairRooms', a, b);
}

/** Edit unpairRooms(room): the room and its twin stay as they are and no longer follow each other. */
export function unpairRooms(room: RoomRef): Edit {
  return edit('unpairRooms', room);
}

/** Edit keepInside(inner, outer?): cuts one room out of another and keeps the cut as either moves. With no outer room, the hole it was in closes. */
export function keepInside(inner: RoomRef, outer?: RoomRef | null): Edit {
  return edit('keepInside', inner, outer);
}

/** Edit adoptRoom(parts, opts?): has Drydock keep track of a room found in the ship; `parts` are its row's in roomList. They stay as they are. */
export function adoptRoom(parts: readonly number[], opts?: AdoptRoomOptions): Edit {
  return edit('adoptRoom', parts, opts);
}

/** Edit layBarrierFloor(lower, upper): lays a barrier in the slab between two stacked rooms, for one so thin that the game sees through it. */
export function layBarrierFloor(lower: RoomRef, upper: RoomRef): Edit {
  return edit('layBarrierFloor', lower, upper);
}

// ------------------------------------------------------------------ edits: corridors and joints

/** Edit addCorridor(spec): adds a corridor, drawn leg by leg ({ run, frame? }) or between two rooms ({ join, rooms }) with an opening of a door's size at each end. It stretches when a room at its end moves. Refused, as by editCorridor: a leg too short for its corners, and legs that run through each other. */
export function addCorridor(spec: CorridorSpec): Edit {
  return edit('addCorridor', spec);
}

/** Edit editCorridor(room, run, opts?): gives a corridor another path. Its side doors keep their places along their legs, so legs keep their ids. A walked space made outside Drydock stays as it is, unless `walkedToo`. */
export function editCorridor(room: RoomRef, run: Run, opts?: NewShapeOptions): Edit {
  return edit('editCorridor', room, run, opts);
}

/** Edit findAnotherWay(link): lays the corridor of a gap again, by the way findWay gives. */
export function findAnotherWay(link: string): Edit {
  return edit('findAnotherWay', link);
}

/**
 * Edit addRoomLink(spec): joins two rooms, or a room and the outside, by a door, an opening or a window of any outline at any
 * angle. Walls are cut where they can be (wallsAt tells which), and the hidden parts it needs are added. Sizes too small for
 * a door are said, not refused. addDoorBetween makes a door and keeps no record.
 */
export function addRoomLink(spec: RoomLinkSpec): Edit {
  return edit('addRoomLink', spec);
}

/** Edit setRoomLink(link, patch): moves or changes a door, opening or window. The old hole closes, and the new one is cut. */
export function setRoomLink(link: string, patch: RoomLinkPatch): Edit {
  return edit('setRoomLink', link, patch);
}

/** Edit removeRoomLink(link): deletes a link of any kind, with the parts Drydock keeps for it, and closes the hole in the wall. */
export function removeRoomLink(link: string): Edit {
  return edit('removeRoomLink', link);
}

/** Edit closeGap(link): joins the two sides of a gap, now that they meet; refused with the reason when they don't. */
export function closeGap(link: string): Edit {
  return edit('closeGap', link);
}

/** Edit addLiftLink(spec): adds a lift between rooms: the car, and at each stop a door with what the game needs. It is for players unless `crew` is true. */
export function addLiftLink(spec: LiftLinkSpec): Edit {
  return edit('addLiftLink', spec);
}

/** Edit setLiftLink(link, patch): changes a lift's stops (given whole) or size, or whether crew ride it. */
export function setLiftLink(link: string, patch: LiftLinkPatch): Edit {
  return edit('setLiftLink', link, patch);
}

/** Edit addSteps(spec): adds a ladder, stairs or a slope between two floors. The same room at both ends joins two of its pieces, and it stays one walked space. */
export function addSteps(spec: StepsSpec): Edit {
  return edit('addSteps', spec);
}

/** Edit markEntrance(room, at, size): marks where an entrance will be, with no parts; null for a room not drawn yet. `at` is the middle of the opening, +z into the ship. */
export function markEntrance(room: RoomRef | null, at: Mat4, size: Vec2): Edit {
  return edit('markEntrance', room, at, size);
}

/** Edit unmarkEntrance(link): takes an entrance's mark away. */
export function unmarkEntrance(link: string): Edit {
  return edit('unmarkEntrance', link);
}

/** Edit addEntrance(spec, down): builds an entrance: a door in the hull with its hidden parts, and the way down to the ground the landing gear stands on. With `down.hangar` it is a door ships can open. */
export function addEntrance(spec: EntranceSpec, down: WayDown): Edit {
  return edit('addEntrance', spec, down);
}

// ------------------------------------------------------------------ edits: people

/** Edit setFiringPoint(station, to): where a fire control station or console fires from: 'station', its own middle, or { at, part? }, a place in the ship that stays there when the station moves and goes with `part` when that moves. */
export function setFiringPoint(station: number, to: FireFrom): Edit {
  return edit('setFiringPoint', station, to);
}

/** Edit addUse(room, spec): adds what a room is for: a station, screen, seat, berth, post, parking spot, launcher or runway. */
export function addUse(room: RoomRef, spec: UseSpec): Edit {
  return edit('addUse', room, spec);
}

/** Edit attachUse(part, to?): has a station, screen, seat or berth take its place from part `to` and move with it. Without `to`, it stays where it is from then on. */
export function attachUse(part: number, to?: number | null): Edit {
  return edit('attachUse', part, to);
}

/** Edit berthHere(station): puts a berth on a station's operator place, so that its crew member starts where they work. */
export function berthHere(station: number): Edit {
  return edit('berthHere', station);
}

/** Edit setSolid(parts, how): how objects meet people: 'through', 'block' (one box stops them) or 'shape' (their shape does, in a few flat pieces, so people pass under an arch). */
export function setSolid(parts: readonly number[], how: Solidity): Edit {
  return edit('setSolid', parts, how);
}

/** Edit keepAboard(room): puts an unseen shell round a room people can leave the ship from (overboard), open where a door, hatch or ladder meets it. */
export function keepAboard(room: RoomRef): Edit {
  return edit('keepAboard', room);
}

/** Edit layCrewPaths(opts?): lays the crew's paths through the rooms they use, in few and long legs. A room's paths stay while they still pass, and those laid by hand always do. */
export function layCrewPaths(opts?: LayPathsOptions): Edit {
  return edit('layCrewPaths', opts);
}

/** Edit keepCrewPaths(on): whether Drydock lays the ship's crew paths again when its rooms change, kept with the ship. Neither way lays or takes away a path by itself. */
export function keepCrewPaths(on: boolean): Edit {
  return edit('keepCrewPaths', on);
}

// ------------------------------------------------------------------ edits: what stands in a room
// Each part named brings its whole set: its prop, a station's own parts, what is attached to it. Nothing is scaled.

/** Edit placeOn(ids, on, opts?): puts things on a floor, a wall, a ceiling or another thing. The side of their box toward it lies on it, or a prop's own foot. On a floor their heading stays, on a wall their up. */
export function placeOn(ids: readonly number[], on: ContentsSurface, opts?: PlaceOnOptions): Edit {
  return edit('placeOn', ids, on, opts);
}

/** Edit arrayContents(ids, spec): copies a set in a row, along a wall if you like, or in a ring round a point. The first copy is the set itself; a placed prop's copies stay linked to its library. */
export function arrayContents(ids: readonly number[], spec: ContentsArray): Edit {
  return edit('arrayContents', ids, spec);
}

/** Edit mirrorContents(ids, plane): flips a set across a plane, or across the middle of a room. It makes no copy. */
export function mirrorContents(ids: readonly number[], plane: MirrorPlane): Edit {
  return edit('mirrorContents', ids, plane);
}

/** Edit alignContents(ids, axis, to, ref?, frame?): lines things up with the one that stays, part `ref`'s, or the first named. */
export function alignContents(ids: readonly number[], axis: 'x' | 'y' | 'z', to: 'min' | 'mid' | 'max', ref?: number | null, frame?: ContentsFrame): Edit {
  return edit('alignContents', ids, axis, to, ref, frame);
}

/** Edit spaceContents(ids, axis, opts?): makes the gaps between things equal. The two at the ends stay; with `gapFt`, the first named does. */
export function spaceContents(ids: readonly number[], axis: 'x' | 'y' | 'z', opts?: SpaceOptions): Edit {
  return edit('spaceContents', ids, axis, opts);
}

// ------------------------------------------------------------------ edits: light

/** Edit bakeRoomLight(on, opts?): bakes the light of some rooms, or onto some faces, into the glow of their corners, in place of the last bake there. The light comes from the faces that shine, and where a room's down isn't the ship's also from what the game would give it upright. Paint and textures stay. Baked light stays on when the crew turn a room dark. */
export function bakeRoomLight(on: BakeOn, opts?: BakeRoomLightOptions): Edit {
  return edit('bakeRoomLight', on, opts);
}

/** Edit clearBakedLight(on): takes baked light off again. Glow painted since stays, and a room the bake set to Dim gets its light back. */
export function clearBakedLight(on: BakeOn): Edit {
  return edit('clearBakedLight', on);
}

/** Edit applyDimFixes(room, keys): makes the fixes of a Dim room that `keys` names (dimFixes), in one step. */
export function applyDimFixes(room: RoomRef, keys: readonly string[]): Edit {
  return edit('applyDimFixes', room, keys);
}

/** Edit removeDimFix(room, key): takes a fix away; its parts, groups and faces are as they were. */
export function removeDimFix(room: RoomRef, key: string): Edit {
  return edit('removeDimFix', room, key);
}

// ------------------------------------------------------------------ questions: rooms

/** A part's number, the name of the room it stands in or joins, and its place on the ship: port or starboard (-1, 1), aft or fore, bottom or top; 0 for the middle. */
export type PartPlace = readonly [part: number, room: string | null, side: number, long: number, high: number];

/** partPlaces(design, companion): where every part is, in the design's order: what a part is named by. */
export function partPlaces(d: Design, c: Companion): readonly PartPlace[] {
  return ask('partPlaces', [d, c]);
}

/** roomList(design, companion): every room, those Drydock keeps track of and those it found in the ship, each walked part once. */
export function roomList(d: Design, c: Companion): readonly RoomRow[] {
  return ask('roomList', [d, c]);
}

/** twinOf(companion, room): the key of a room's twin (pairRooms), or null for a room without one. */
export function twinOf(c: Companion, room: RoomRef): string | null {
  return ask('twinOf', [c, room]);
}

/** upAt(design, companion, room, at): the up that people have at a place of a room, which in a ring or a ball is another one at each. Null for the room: as the game finds it at the place. Quick enough for each frame. */
export function upAt(d: Design, c: Companion, room: RoomRef | null, at: Vec3): Vec3 {
  return ask('upAt', [d, c, room, at]);
}

/**
 * roomSides(companion, room): the floors, walls and ceilings of a room by its record, drawn or not, as placeOn names them ("floor", "ceiling", 'p1.3'); a side can come several times. `tris`:
 * nine numbers a triangle, in the ship, counterclockwise as one sees it from inside the room. Empty for a room of a model or of the hull's inside. Doors and other joints aren't cut from them.
 */
export function roomSides(c: Companion, room: RoomRef): readonly RoomSide[] {
  return ask('roomSides', [c, room]);
}

/**
 * proposeRoom(design, at, companion?): a room for a closed space round the point `at` that has no walked part, with the openings it leaks through. For makeRoom; nothing is added. With the
 * companion a hull part counts as closed where only Drydock's own holes are in it.
 */
export function proposeRoom(d: Design, at: Vec3, c?: Companion): RoomProposal {
  return ask('proposeRoom', [d, at, c]);
}

/** notRecovered(design, companion): what a lost companion file took with it, in words; empty when nothing was lost. Ask it only where a companion was expected, since a ship made elsewhere never had one. */
export function notRecovered(d: Design, c: Companion): readonly string[] {
  return ask('notRecovered', [d, c]);
}

/** roomEdges(design, companion, room): every edge of a room's walked space in the ship, and what holds people there. A curved side gives one for each flat of it, under one key. */
export function roomEdges(d: Design, c: Companion, room: RoomRef): readonly RoomEdge[] {
  return ask('roomEdges', [d, c, room]);
}

/** roomSpace(design, companion, room): how the space of a room from a hull part was worked out, and how far from the hull people stop; null for any other room. */
export function roomSpace(d: Design, c: Companion, room: RoomRef): RoomSpaceAs | null {
  return ask('roomSpace', [d, c, room]);
}

/** platformHeight(design, companion, room): how high a platform's gravity goes, and whether it can be chosen there (setRoom's gravityHeight). */
export function platformHeight(d: Design, c: Companion, room: RoomRef): PlatformHeight {
  return ask('platformHeight', [d, c, room]);
}

/** wholeFloor(design, companion, room, at): the outline of a floor from wall to wall of a room at the height of `at`, a closed ring in the ship; null where the room has none there. */
export function wholeFloor(d: Design, c: Companion, room: RoomRef, at: Vec3): readonly Vec3[] | null {
  return ask('wholeFloor', [d, c, room, at]);
}

/** firingPoint(design, companion, station): where a fire control station or console fires from. Refused for any other part. */
export function firingPoint(d: Design, c: Companion, station: number): FiringPoint {
  return ask('firingPoint', [d, c, station]);
}

/** voidTroubles(design, companion, part, faces): what would be wrong with hidden part `part` if it had these faces, as a drag has them, each with the faces to mark. */
export function voidTroubles(d: Design, c: Companion, part: number, faces: readonly Face[]): readonly VoidTrouble[] {
  return ask('voidTroubles', [d, c, part, faces]);
}

/** roomContents(design, companion, room): the parts that move with a room, each with the rule that says so. */
export function roomContents(d: Design, c: Companion, room: RoomRef): readonly RoomPart[] {
  return ask('roomContents', [d, c, room]);
}

/** paintLost(design, companion, room, surfaces, innerWalls): the painted surfaces a room would lose with these set to 'none', by name, and with innerWalls false the paint on walls copied from its hull part. Surfaces changed by hand stay. Empty when nothing would be lost. */
export function paintLost(d: Design, c: Companion, room: RoomRef, surfaces: RoomSurfaces, innerWalls = true): readonly string[] {
  return ask('paintLost', [d, c, room, surfaces, innerWalls]);
}

/** roomPlaced(design, companion, room): how a room sits in the ship: corners outside the hull, its least height, rooms it overlaps, and its edges. */
export function roomPlaced(d: Design, c: Companion, room: RoomRef): RoomPlaced {
  return ask('roomPlaced', [d, c, room]);
}

/** snapPoints(design, companion, near): what a room dragged within `near` can snap to: rooms, their floors, and the hull. */
export function snapPoints(d: Design, c: Companion, near: Box): readonly SnapPoint[] {
  return ask('snapPoints', [d, c, near]);
}

/** contactOn(design, companion, ids, on, opts?): where placeOn would put these parts. Null when there is nothing of that surface under them, or over them for a ceiling. */
export function contactOn(d: Design, c: Companion, ids: readonly number[], on: ContentsSurface, opts?: PlaceOnOptions): Contact | null {
  return ask('contactOn', [d, c, ids, on, opts]);
}

/** planFollow(design, companion, moves): what follows when these rooms move, each by its matrix: the corridors that stretch, the links that become gaps, and those that close again. */
export function planFollow(d: Design, c: Companion, moves: readonly RoomMove[]): FollowPlan {
  return ask('planFollow', [d, c, moves]);
}

// ------------------------------------------------------------------ saved rooms

/**
 * Edit saveRoom(rooms, name, opts?), sent to a prop library: makes a prop of one room or several with the joints between them,
 * or takes in what stands in them now. The library keeps the rooms as its own, so a change of one there is a change of the
 * prop. `from` ({ design, companion }) copies them in from a ship first.
 */
export function saveRoom(rooms: RoomRef | readonly RoomRef[], name: string, opts?: SaveRoomOptions): Edit {
  return edit('saveRoom', rooms, name, opts);
}

/**
 * Edit placeRoom(lib, prop, at, opts?): places a saved room. Its rooms become rooms of this ship with names of their own, and
 * their hidden parts are made where they stand. `at` takes the library's frame of its first room to the ship, and may scale
 * it evenly or mirror it. placeProps takes a saved room too.
 */
export function placeRoom(lib: LibraryInput, prop: string, at: Mat4, opts?: PlaceRoomOptions): Edit {
  return edit('placeRoom', lib, prop, at, opts);
}

/** Edit setPropFoot(prop, foot), sent to a prop library: where the prop stands on what is under it, a frame in the prop's own frame with +z up out of its base; null for the box round it. */
export function setPropFoot(prop: string, foot: Mat4 | null): Edit {
  return edit('setPropFoot', prop, foot);
}

/** savedRooms(design, companion): the saved rooms of a prop library. */
export function savedRooms(d: Design, c: Companion): readonly SavedRoom[] {
  return ask('savedRooms', [d, c]);
}

/** roomCopies(design, companion): the placed copies of saved rooms that still follow their library, with what each has of its own. */
export function roomCopies(d: Design, c: Companion): readonly RoomCopy[] {
  return ask('roomCopies', [d, c]);
}

/** roomCost(design, companion, room): what a room takes of the ship's memory, and how often the game draws what stands in it. */
export function roomCost(d: Design, c: Companion, room: RoomRef): RoomCost {
  return ask('roomCost', [d, c, room]);
}

/** roomCosts(design, companion): every room's cost, and last the rest of the ship (`room` null). Their bytes add up to memoryBreakdown's total. */
export function roomCosts(d: Design, c: Companion): readonly RoomCost[] {
  return ask('roomCosts', [d, c]);
}

/** gameLoad(design, companion, of?): what the ship or a room ({ room }) costs the game, as counts and as shares of what it can take. */
export function gameLoad(d: Design, c: Companion, of?: LoadOf | null): GameLoad {
  return ask('gameLoad', [d, c, of]);
}

/** fitWalked(design, parts, opts?): a walked space fitted to a modeled room, which is its Room and Mesh parts `parts`. For makeRoom or reshapeRoom: `{ seen: { kind: 'fit', of: parts, options, pieces } }`. It can take seconds; fitWalkedSteps is the same in steps. */
export function fitWalked(d: Design, parts: readonly number[], opts?: FitAsk): FitResult {
  return ask('fitWalked', [d, parts, opts]);
}

/**
 * fitWalkedSteps(design, parts, opts?): fitWalked as a generator of steps: `{ done: 0, of: 2 }`, then the coarse fit to show
 * meanwhile, then the end. A step can't be interrupted, so a host that must stay responsive runs it in a thread of its own
 * and stops it by ending that thread, as it does with finalizeCopy; then it hands the result to keepFit where the edit runs.
 */
export function* fitWalkedSteps(d: Design, parts: readonly number[], opts?: FitAsk): Generator<FitStep, FitResult> {
  yield { done: 0, of: 2 };
  yield { done: 1, of: 2, coarse: ask('fitCoarse', [d, parts, opts]) as FitResult };
  return fitWalked(d, parts, opts);
}

/** keepFit(design, parts, opts, fit): keeps a fit made in another thread, so that the edit that asks for it finds it done. Refused when the parts, frame or options are no longer what it was made from. */
export function keepFit(d: Design, parts: readonly number[], opts: FitAsk | undefined, fit: FitResult): void {
  ask('keepFit', [d, parts, opts, fit]);
}

// ------------------------------------------------------------------ questions: floors

/** roomFloors(design, companion): the heights the floors of the ship's rooms are at, the lowest first, with the rooms on each. A room that leans or is weightless is on none. */
export function roomFloors(d: Design, c: Companion): readonly RoomFloor[] {
  return ask('roomFloors', [d, c]);
}

// ------------------------------------------------------------------ questions: joints and entrances

/** findWay(design, companion, link): a way round what blocks the corridor of a gap, or null when there is none. findAnotherWay lays it. */
export function findWay(d: Design, c: Companion, link: string): Run | null {
  return ask('findWay', [d, c, link]);
}

/** wallsAt(design, companion, at, outline): the walls an opening here would go through, from the first room outward, and whether each can be cut. */
export function wallsAt(d: Design, c: Companion, at: Mat4, outline: RoomLinkSpec['outline']): readonly WallAt[] {
  return ask('wallsAt', [d, c, at, outline]);
}

/** How far over the floor a part that lies on it is put, in feet. */
const OVER_FLOOR_FT = 0.05;

/**
 * useFrame(type, at, ahead, up): the frame addUse takes for a part of `type` at `at`; `ahead` and `up` are unit vectors square
 * to each other. A station or a screen stands up and looks along `ahead`, toward its user. Everything else (a console, berth,
 * post, parking spot, launcher or runway) lies on the floor, just over `at`, with its top edge toward `ahead`: the game takes
 * that for the way its person or craft looks (PositionMatrix and OperatorStation, OpenShoresMain@063e763
 * src/lib/data/designs/auscparts.cpp:17308-17349, 18391-18403, 18820-18829, 19460-19471, 19551-19563), a launcher throws that
 * way, and a runway comes in that way (auscparts.cpp:21948-21958, src/lib/global/effects/pslandingsystem.cpp:23).
 */
export function useFrame(type: number, at: Vec3, ahead: Vec3, up: Vec3): Mat4 {
  const stands = PART_REFERENCE[type]?.placement === 'wall-quad';
  const [y, z] = stands ? [up, ahead] : [ahead, up];
  const o = stands ? at : at.map((v, i) => v + up[i]! * OVER_FLOOR_FT);
  const x = [y[1] * z[2] - y[2] * z[1], y[2] * z[0] - y[0] * z[2], y[0] * z[1] - y[1] * z[0]];
  return [x[0]!, y[0], z[0], o[0]!, x[1]!, y[1], z[1], o[1]!, x[2]!, y[2], z[2], o[2]!, 0, 0, 0, 1];
}

/** entranceDrop(design, at): how far an entrance is over the ground when the ship has landed, and what stands in the way down. `at` is a place on its sill, +z into the ship. */
export function entranceDrop(d: Design, at: Mat4): EntranceDrop {
  return ask('entranceDrop', [d, at]);
}

/** bayFit(design, companion, room, craft, opts?): whether a ship, a box or a vehicle fits a bay, at rest and on the way in: by the game's rule, which follows its pivot, and by Drydock's, which follows its whole hull. */
export function bayFit(d: Design, c: Companion, room: RoomRef, craft: BayCraft, opts?: BayTry): BayFit {
  return ask('bayFit', [d, c, room, craft, opts]);
}

// ------------------------------------------------------------------ questions: people

/** roomUses(design, companion, room): what a room does in the game: its stations, screens, seats, berths and the like, each with what is wrong with it. */
export function roomUses(d: Design, c: Companion, room: RoomRef): readonly RoomDoes[] {
  return ask('roomUses', [d, c, room]);
}

/** solidityOf(design, companion, part): how an object meets people now, as setSolid set it. */
export function solidityOf(d: Design, c: Companion, part: number): Solidity {
  return ask('solidityOf', [d, c, part]);
}

/** overboard(design, companion, room): the places of a room where people leave the ship, each with the state it happens in, landed or flying. */
export function overboard(d: Design, c: Companion, room: RoomRef): readonly { readonly at: Vec3; readonly state: DesignState }[] {
  return ask('overboard', [d, c, room]);
}

/** crewSegments(design, companion, room): how many path segments a room would add if crew used it. */
export function crewSegments(d: Design, c: Companion, room: RoomRef): number {
  return ask('crewSegments', [d, c, room]);
}

/** pathScore(design, companion, state?): how good the ship's crew paths are, over the trips from its berths to its stations. */
export function pathScore(d: Design, c: Companion, state?: DesignState): PathScore {
  return ask('pathScore', [d, c, state]);
}

/** routeInShip(design, companion, from, to, state?): the crew's way on foot from one point to another, the way with lifts, and which the game would take. The state's doorIs and liftAt set single doors and lifts. */
export function routeInShip(d: Design, c: Companion, from: Vec3, to: Vec3, state?: DesignState): ShipRoute {
  return ask('routeInShip', [d, c, from, to, state]);
}

/** crewReach(design): every berth of crew, officers and troops, with the station whoever starts there takes, as the game gives them out, and how they get to it: from their berth, in a straight line, or by the crew paths. Null for a station: all of their kind are taken. */
export function crewReach(d: Design): readonly BerthReach[] {
  return ask('crewReach', [d]);
}

/** liftDependents(design, companion): for each lift, the berths and stations that can't be reached without it. */
export function liftDependents(d: Design, c: Companion): readonly LiftDependents[] {
  return ask('liftDependents', [d, c]);
}

// ------------------------------------------------------------------ questions: checks

/** interiorProblems(design, companion): what the checks of the interior find (INTERIOR_CHECKS). checkDesign has none of them, as it is given no companion. None blocks Finalize. */
export function interiorProblems(d: Design, c: Companion): readonly Problem[] {
  return ask('interiorProblems', [d, c]);
}

/** unanswered(design, companion, problems): checkDesign's problems without those the rooms' record answers, such as a low ceiling in a crawlspace. Show the rest with interiorProblems. */
export function unanswered(d: Design, c: Companion, problems: readonly Problem[]): readonly Problem[] {
  return ask('unanswered', [d, c, problems]);
}

/**
 * problemCauses(design, companion, problems): the problems as a person would tell them, a line a cause: how bad, which rooms, how far, what mends it, and
 * where to work on it. Give it everything the checks found (allChecks, interiorProblems, gearProblems); each cause names its problems by their
 * places in that list. What the user ignores (setIgnored) is apart, in `ignored`: list, count and mark the `causes` alone. The ship is ready for the game when no cause is 'stops' and the check was complete.
 */
export function problemCauses(d: Design, c: Companion, problems: readonly Problem[]): ProblemCauses {
  return ask('problemCauses', [d, c, problems]);
}

// ------------------------------------------------------------------ questions: light

/** dimFixes(design, companion, room): the fixes a room has, then those it could have for its windows and seats while it is Dim, each with its cost. */
export function dimFixes(d: Design, c: Companion, room: RoomRef): readonly DimFix[] {
  return ask('dimFixes', [d, c, room]);
}

/** dimRoomNotes(design, companion, rooms): what Dim light does to the windows and seats of these rooms, in words, with the way out. Empty for rooms that aren't Dim. */
export function dimRoomNotes(d: Design, c: Companion, rooms: readonly RoomRef[]): readonly string[] {
  return ask('dimRoomNotes', [d, c, rooms]);
}

/** lightFaces(design, companion, on): the faces a bake takes for lights when none are named. */
export function lightFaces(d: Design, c: Companion, on: BakeOn): readonly FacesOfPart[] {
  return ask('lightFaces', [d, c, on]);
}

/** bakeRoomLightSteps(design, companion, on, opts?): works a bake out ahead, some places a step, so that the edit finds it done. Run it where the edit will run; to stop the bake, take no more steps. */
export function* bakeRoomLightSteps(d: Design, c: Companion, on: BakeOn, opts?: BakeRoomLightOptions): Generator<BakeStep, void> {
  let step: BakeStep;
  do {
    step = ask('bakeSlice', [d, c, on, opts]);
    yield step;
  } while (step.done < step.of);
}
