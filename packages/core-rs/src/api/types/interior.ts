// SPDX-License-Identifier: MIT
// The interior's types: what its edits take and its questions answer (rust/src/interior). Rust alone has them: the
// TypeScript core never had an interior. The record's own types are in companion/rooms.ts. Feet, and degrees where a name says so.
import type {
  Companion,
  Box, Corner, Design, DesignState, Face, FitOptions, GapReason, GravityArea, LightArea, MakeDoorOptions, Mat4, Piece, Problem, RoomRecord, RoomSpec, RouteExplanation, Run, Space, UvSelection, Vec2, Vec3,
} from './api';
import type { GravityHeight, Players } from './companion/rooms';

// ------------------------------------------------------------------ what the edits take

/** A room: its key ('room-1'), or the id of any part it owns, is made of, or is told belongs to it. */
export type RoomRef = string | number;
/** A room's plain surfaces: Drydock draws the 'plain' ones, and leaves the others to the user. */
export type RoomSurfaces = RoomRecord['surfaces'];
/** How a room interacts with closed Hull parts that cross it: keep the room whole, boolean-cut crossing hulls, or trim the room to the hull. */
export type RoomHull = 'whole' | 'cut' | 'trim';
/** A room that starts as a box, a round or a domed room of a size [x, y, height]. `frame` puts it (room to ship); left out, it stands at the ship's origin. */
export interface StarterShape {
  /** A ball is walked on its inside all round, and its middle is weightless. */
  readonly starter: 'box' | 'round' | 'dome' | 'ball';
  readonly size: Vec3;
  readonly frame?: Mat4;
}
/** A space as the record has it. `walked` left out: the seen space, and for a model or the hull's inside the answer says to draw where people can walk. Null: a room for looks only. */
export interface SpaceShape {
  readonly seen: Space;
  readonly walked?: Space | 'seen' | null;
  readonly frame?: Mat4;
}
/** All of the inside of a hull part, with the hull itself for walls. `at`: a place in the ship inside it, for a part that has several insides; the roomiest when left out. */
export interface InsideShape {
  readonly inside: number;
  readonly at?: Vec3;
  /** How far people stay from the hull, from 0 to what there is room for. Left out: 2.35 ft, and less in a part under 6.7 ft wide. */
  readonly insetFt?: number;
  readonly frame?: Mat4;
}
/** A room's shape: a starter, a space, the inside of a hull part, or a box or footprint in the ship as addRoom takes it. */
export type RoomShape = StarterShape | SpaceShape | InsideShape | RoomSpec;
/** For a room that is a platform in another one: a floor with a gravity of its own. */
export interface PlatformOptions {
  readonly in: RoomRef;
  /** Left out: 'jump-out'. */
  readonly gravityHeight?: GravityHeight;
  /** From wall to wall of its room, at the height of the shape's frame; the shape's outline doesn't matter then. */
  readonly whole?: boolean;
  /** A joint of its room, by its key, that opens onto the platform from then on. */
  readonly joint?: string;
  /**
   * Where people walk in its room by parts that were made outside Drydock, or changed by hand, those are made again in the same shape with the platform cut out of them, and the answer says so. Left
   * out, the platform is refused there. Only with the user's yes.
   */
  readonly walkedToo?: boolean;
}
/** What a new room has besides its shape. */
export interface MakeRoomOptions {
  readonly name?: string;
  /** Left out: all plain, and none for the inside of a hull part. */
  readonly surfaces?: RoomSurfaces;
  /** Floor and ceiling show pictures of their own, which take two of the ship's slots, or false: what the walls show. Left out: true. */
  readonly ownPictures?: boolean;
  /** Walls, floor and ceiling show one flat color and no texture, which takes no slot. It goes before `ownPictures`. Left out: false. */
  readonly flatColor?: boolean;
  /** Left out: 'Bright'. */
  readonly light?: LightArea['light'];
  readonly sunlit?: boolean;
  /** Left out: straight down, and none in the inside of a hull part. */
  readonly gravity?: readonly GravityArea[];
  /** Crew use it. Left out: yes, but for a room cut into so many patches of gravity that it is a space for players. */
  readonly crew?: boolean;
  /** Who can use what is stored here: the game's byte. */
  readonly access?: number;
  /** It blocks sight, by barriers along the walls that aren't plain. */
  readonly sight?: boolean;
  readonly corridor?: boolean;
  /** A crawlspace: a low ceiling is meant. */
  readonly crawl?: boolean;
  readonly note?: NonNullable<RoomRecord['note']>;
  /** With the hull's own inside as the seen space: copy the hull's inner faces as the room's own walls. */
  readonly line?: boolean;
  /** The same room on the ship's other side too, mirrored across x = 0, as its twin (pairRooms). The two get ", starboard" and ", port" after the name. */
  readonly twin?: boolean;
  /** How the room meets closed Hull parts: 'whole' (default), 'cut' (boolean-subtract from crossing hulls), or 'trim' (clip room to hull). */
  readonly atHull?: RoomHull;
  /** It is a platform. */
  readonly platform?: PlatformOptions;
}
/** What to change of a room; what is left out stays. Lists are given whole. */
export interface RoomPatch {
  readonly name?: string;
  readonly surfaces?: RoomSurfaces;
  /** Floor and ceiling show pictures of their own, which take two of the ship's slots, or false: what the walls show. Left out: as it is. */
  readonly ownPictures?: boolean;
  /** Walls, floor and ceiling show one flat color and no texture. `ownPictures` alone takes it off. Left out: as it is. */
  readonly flatColor?: boolean;
  readonly light?: readonly LightArea[];
  readonly gravity?: readonly GravityArea[];
  readonly crew?: boolean;
  readonly access?: number;
  readonly sight?: boolean;
  readonly corridor?: boolean;
  readonly crawl?: boolean;
  /** Null takes it away. */
  readonly note?: NonNullable<RoomRecord['note']> | null;
  /** Its plain ceiling glows as a new room's does, or not at all. */
  readonly ceilingGlows?: boolean;
  /** How the room meets closed Hull parts: 'whole', 'cut', or 'trim'. */
  readonly atHull?: RoomHull;
  /** Of a platform. */
  readonly gravityHeight?: GravityHeight;
  /** Of a room made from a hull part: walls of its own, copied from the hull's inner faces, or none. */
  readonly innerWalls?: boolean;
  /** Of a room made from a hull part, or trimmed to the hull: how far people stay from the hull, from 0 to what there is room for. */
  readonly insetFt?: number;
  /** Corrections to which parts move with the room. */
  readonly belongs?: { readonly add?: readonly number[]; readonly remove?: readonly number[] };
}
/** Eye heights of the players a ship is for, in feet, and how high the largest one's middle is over the floor, which a character file tells (`largestMiddleFt`). */
export type PlayerSizes = Partial<Players> & { readonly largestMiddleFt?: number };
export interface RemoveRoomOptions {
  /** Delete what stands in it too. Left out: only the parts Drydock keeps for it go. */
  readonly contents?: boolean;
  /**
   * Delete the parts it is made of too, whoever made them: its walked space, walls and light, and what its joints have but for their doors.
   * Left out, the parts of a room made elsewhere stay, and it is listed again as one Drydock doesn't keep track of. What another room uses stays.
   */
  readonly parts?: boolean;
}
/** Options for regenerateInnerWalls. */
export interface RegenerateInnerWallsOptions {
  /** Source closed Hull part id for rooms not backed by a Hull Interior. */
  readonly hull?: number;
}
/** One side of a room, moved outward by `byFt`, inward when under 0. `side` is as in resizeRoom: 'floor', 'ceiling' or a wall's key such as 'p1.2'. */
export interface WallMove {
  readonly room: RoomRef;
  readonly side: string;
  readonly byFt: number;
}
/** For the edits that give a room another shape: resizeRoom, reshapeRoom and editCorridor. */
export interface NewShapeOptions {
  /**
   * A walked space that was made outside Drydock is made again in the room's new shape, as letDrydockKeep does, in the same step. Its own shape
   * is lost, and the answer says so. Left out, it stays as it is, and the answer says that people don't walk in the new shape. Only with the
   * user's yes.
   */
  readonly walkedToo?: boolean;
}
export interface ScaleRoomOptions {
  /** Scale its contents too, for a room for looks only. */
  readonly contents?: boolean;
}
export interface AdoptRoomOptions {
  readonly name?: string;
  /** A room for each of the parts, in place of one for them all. */
  readonly split?: boolean;
  readonly corridor?: boolean;
}
/** A corridor drawn leg by leg, in `frame` (the ship's own when left out). */
export interface DrawnCorridor {
  readonly run: Run;
  readonly frame?: Mat4;
  readonly name?: string;
  readonly surfaces?: RoomSurfaces;
  /** Floor and ceiling show pictures of their own, which take two of the ship's slots, or false: what the walls show. Left out: true. */
  readonly ownPictures?: boolean;
  /** Walls, floor and ceiling show one flat color and no texture, which takes no slot. It goes before `ownPictures`. Left out: false. */
  readonly flatColor?: boolean;
  readonly light?: LightArea['light'];
  /** Its ends stay closed where they meet a room. */
  readonly walled?: boolean;
}
/** A corridor from one room to another: the two doors' places in the ship, the floor's middle in the doorway, each with its +z toward its room. */
export interface JoiningCorridor {
  readonly join: readonly [Mat4, Mat4];
  readonly rooms: readonly [RoomRef, RoomRef];
  /** The doors' outline. */
  readonly outline?: readonly Corner[];
  readonly width?: number;
  readonly height?: number;
  readonly name?: string;
  readonly surfaces?: RoomSurfaces;
  /** Floor and ceiling show pictures of their own, which take two of the ship's slots, or false: what the walls show. Left out: true. */
  readonly ownPictures?: boolean;
  /** Walls, floor and ceiling show one flat color and no texture, which takes no slot. It goes before `ownPictures`. Left out: false. */
  readonly flatColor?: boolean;
  readonly light?: LightArea['light'];
  /** Its ends stay closed where they meet a room. */
  readonly walled?: boolean;
}
export type CorridorSpec = DrawnCorridor | JoiningCorridor;
/** A door, opening or window. `at`: its outline's plane in the ship, +z toward the first room. */
export interface RoomLinkSpec {
  readonly kind: 'door' | 'opening' | 'window';
  readonly from: RoomRef;
  readonly to: RoomRef | 'outside';
  readonly at: Mat4;
  readonly outline: readonly Corner[];
  /** The id of a door that is there already, or how to make one. */
  readonly door?: number | MakeDoorOptions;
  readonly crew?: boolean;
  /** To the outside alone: the opening's outline at the hull, in the plane of `outline`. The way between the two is lofted, and keeps to the hull when that is reshaped. Left out: the same one. */
  readonly outer?: readonly Corner[];
  /** An opening to the outside alone: whether an unseen barrier keeps people from stepping off its rim, in a floor all round it, in a wall across its foot. A ship comes in over the barrier. Left out: nobody is held. */
  readonly hold?: boolean;
}
export type RoomLinkPatch = Partial<Pick<RoomLinkSpec, 'at' | 'outline' | 'crew' | 'outer' | 'hold'>> & {
  /** A door for the opening, or 'none' to take its door out and leave the opening. In a hallway's whole end a door gets wall round it, unless `outline` says how large. */
  readonly door?: RoomLinkSpec['door'] | 'none';
};
/** A lift's stop: a room, and the middle of the car's floor there in the ship, +z up in the car and +x out of its door. */
export interface LiftLinkStop {
  readonly room: RoomRef;
  readonly at: Mat4;
  /** Left out: its room's name, which follows when the room is renamed. */
  readonly name?: string;
  /** The outline of the door there. */
  readonly outline?: readonly Corner[];
}
export interface LiftLinkSpec {
  /** Two or more, 31 at most. */
  readonly stops: readonly LiftLinkStop[];
  /** The car's inside, [width, depth, height]. */
  readonly size?: Vec3;
  /** A piece of a room's floor that is the car, in place of a size. */
  readonly car?: { readonly room: RoomRef; readonly piece: string };
  /** Crew ride this lift. Left out: it is for players, and crew walk where they can. */
  readonly crew?: boolean;
  readonly name?: string;
}
export type LiftLinkPatch = Partial<Pick<LiftLinkSpec, 'stops' | 'size' | 'crew'>>;
/** Steps between two floors, each foot a room and a point on its floor in the ship. The same room at both ends joins two of its pieces. */
export interface StepsSpec {
  readonly kind: 'ladder' | 'stairs' | 'slope';
  readonly from: { readonly room: RoomRef; readonly at: Vec3 };
  readonly to: { readonly room: RoomRef; readonly at: Vec3 };
  readonly width?: number;
  /** A stair's highest riser; 0.6 when left out. */
  readonly riser?: number;
}
/** A marked entrance by its link, or a new one: `at` is its sill in the ship, +z into the ship. */
export type EntranceSpec = { readonly link: string } | { readonly room: RoomRef; readonly at: Mat4; readonly outline: readonly Corner[] };
/** How people get down from an entrance. */
export interface WayDown {
  readonly by: 'none' | 'ladder' | 'ramp' | 'stairs';
  readonly width?: number;
  /** It is there only while the landing gear is down. */
  readonly withGear?: boolean;
  /** A door that ships can open from inside and outside, and vehicles too when asked. */
  readonly hangar?: { readonly remoteVehicle?: boolean };
}
export type UseKind = 'station' | 'screen' | 'seat' | 'berth' | 'post' | 'pads' | 'parking' | 'launcher' | 'storage' | 'runway' | 'hangar';
/** Storage is the room's own access (setRoom), a hangar is built by addEntrance, and pads are set on a transporter station: none is added this way. */
export interface UseSpec {
  readonly kind: Exclude<UseKind, 'storage' | 'hangar' | 'pads'>;
  /** The part type, by number or name, where the kind has several. */
  readonly type?: number | string;
  /** Its place in the ship. */
  readonly at?: Mat4;
  /** A part it takes its place from and moves with. */
  readonly attachTo?: number;
  /** Where someone sits or stands. */
  readonly place?: { readonly at: Vec3; readonly facing: Vec3; readonly posture: string };
  /** For a station: a block of a desk under its screen, which it is attached to. */
  readonly desk?: 'block';
  /** For a station whose operator sits: a block of a seat under them, in the group its light has. */
  readonly seat?: 'block';
  /** For a station: the catalog number of what it works (setPartModule). Left out, the note says what is still to choose. */
  readonly module?: number;
}

/** A surface things are put on, or a row runs along: a place on a face of a part, or a room's floor, ceiling or wall by its key ('p1.3'). */
export type ContentsSurface = { readonly part: number; readonly face: number; /** Where the middle of the base goes, in the ship. */ readonly at: Vec3 } | { readonly room: RoomRef; readonly side: string; /** A place in the ship to look from in place of the thing's own middle: what is under, over or nearest it. */ readonly at?: Vec3 };
/** Whose axes a direction is along. 'room': z is the room's up where the first thing stands, and x the room's own as near as that allows. */
export type ContentsFrame = 'room' | 'ship';
export interface PlaceOnOptions {
  /** Move them there and turn nothing. */
  readonly keepTurn?: boolean;
}
export type ContentsArray =
  | {
      /** With `along`, x of the step is to the right as one faces the wall, y into it, and z up. */
      readonly line: { readonly count: number; readonly step: Vec3 };
      readonly frame?: ContentsFrame;
      /** A wall. */
      readonly along?: ContentsSurface;
    }
  | { readonly radial: { readonly count: number; /** 'z', the room's up, when left out. */ readonly axis?: 'x' | 'y' | 'z' | Vec3; /** The ring's middle, in the ship. */ readonly through: Vec3; readonly sweepDeg?: number }; readonly frame?: ContentsFrame };
export type MirrorPlane = { readonly at: Vec3; readonly normal: Vec3 } | { readonly room: RoomRef; /** The room's own axis the plane is square to. */ readonly axis: 'x' | 'y' };
export interface SpaceOptions {
  readonly gapFt?: number;
  readonly frame?: ContentsFrame;
}
export interface Contact {
  /** Ship to ship: a turn and a move. */
  readonly matrix: Mat4;
  /** The room's up there. */
  readonly up: Vec3;
  /** What told where the base is: the prop's own foot, or the box round the things. */
  readonly base: 'stated' | 'box';
  /** How far over the place the base is, where a step or a rug beside it rises under it. */
  readonly gapFt: number;
}
/** How an object meets people: they walk through it, one box stops them, or its shape in a few flat pieces does. */
export type Solidity = 'through' | 'block' | 'shape';
export interface LayPathsOptions {
  /** These rooms alone. Left out: every room crew use. */
  readonly rooms?: readonly RoomRef[];
  /** Lay all of Drydock's paths anew, not only those that no longer pass. */
  readonly replace?: boolean;
}

// ------------------------------------------------------------------ what the questions answer

/** A row of the room list: a room Drydock keeps track of, or one found in the ship. */
export interface RoomRow {
  /** Null for a room that was found: adoptRoom(parts) keeps track of it. */
  readonly key: string | null;
  /** Its walked parts, or for a room for looks only its Room and Mesh parts. */
  readonly parts: readonly number[];
  readonly name: string;
  readonly kind: 'room' | 'corridor' | 'look-only';
  /** The height of its lowest floor in the ship; null for a room that leans, is weightless or is for looks only. */
  readonly floorFt: number | null;
  /** Two doors, and over three times as long as wide: it may be a corridor. */
  readonly maybeCorridor: boolean;
  /** It is a platform: a floor in another room with a gravity of its own. */
  readonly platform: boolean;
  /** The key of the room a platform stands in; null for every other room. */
  readonly within: string | null;
}
/** How high a platform's gravity goes now, and whether it can be chosen: not where the room round it has the same down. */
export interface PlatformHeight {
  readonly ft: number;
  readonly shown: boolean;
}
/** How the space of a room from a hull part was worked out: by the part's own faces moved in, or by rings along it; and how far from the hull people stop at most. */
export interface RoomSpaceAs {
  readonly way: 'faces' | 'rings';
  readonly farthestFt: number;
}
/** Where a bay fires from, in the ship. */
export interface FiringPoint {
  readonly at: Vec3;
  /** It is the station's own middle, and goes with it. */
  readonly atStation: boolean;
  /** The part it was picked on, which it goes with; null at the station, in open space, and where that part is gone. */
  readonly part: number | null;
  /** The part it was picked on was deleted. */
  readonly lost: boolean;
}
/** Where setFiringPoint puts it: back at the station, or at a place in the ship, on `part` when it is to go with one. */
export type FireFrom = 'station' | { readonly at: Vec3; readonly part?: number };
export interface RoomProposal {
  /** For makeRoom: { seen: { kind: 'pieces', pieces }, frame }. Where the floor and the ceiling aren't two planes there are several, which go along with both. None when no closed space was found there. */
  readonly pieces: readonly Piece[];
  /** For makeRoom's `walked` where there are no pieces: all of the inside of one hull part, which the room goes with then. */
  readonly walked: Space | null;
  readonly frame: Mat4 | null;
  /** Openings the space leaks through. */
  readonly leaks: readonly { readonly at: Vec3; readonly widthFt: number }[];
}
/** What holds people at an edge: 'goes-on' when another walked space follows, 'open' when the user left it so, 'no' when nothing does and people fall out. */
export type EdgeHolds = 'hull' | 'window' | 'barrier' | 'goes-on' | 'open' | 'no';
/** One flat of a side of a room's walked space, in the ship. The key names the piece and its side, 'p1.3', as setRoomEdge takes it. */
export interface RoomEdge {
  readonly key: string;
  readonly holds: EdgeHolds;
  readonly a: Vec3;
  readonly b: Vec3;
  /** The part that holds it along its whole length. */
  readonly by: number | null;
}
export interface VoidTrouble {
  readonly kind: 'open' | 'bent' | 'inside-out' | 'coincides' | 'outside-room';
  /** The faces to mark, by number in those given. */
  readonly faces: readonly number[];
  readonly text: string;
}
/** One side of a room by its record (roomSides). */
export interface RoomSide {
  readonly side: string;
  readonly tris: readonly number[];
}
/** Who starts at a berth, and where they work (crewReach). */
export interface BerthReach {
  readonly berth: number;
  readonly kind: 'crew' | 'officer' | 'troop';
  readonly station: number | null;
  readonly how: 'berth' | 'line' | 'walk' | null;
}
/** A part that moves with a room, and the rule that says so: Drydock keeps it for the room, the user added it, its station set, group or wall is there, it stands inside, or it is attached to a part that does. */
export interface RoomPart {
  readonly part: number;
  readonly why: 'own' | 'added' | 'set' | 'group' | 'wall' | 'inside' | 'attached';
}
/** A height that rooms' floors are at. Floors within a quarter of a foot of each other are one. */
export interface RoomFloor {
  readonly z: number;
  /** The rooms standing there, by key ('read:' and its lowest part's id for one that was found), and their names in the same order. */
  readonly rooms: readonly string[];
  readonly names: readonly string[];
}
export type SnapKind = 'corner' | 'wall' | 'center' | 'floor' | 'hull';
export interface SnapPoint {
  readonly at: Vec3;
  readonly kind: SnapKind;
}
export interface RoomPlaced {
  /** Corners of the room that are outside the hull. */
  readonly outsideHull: readonly Vec3[];
  /** The least height of its walked space, floor to top; null for a room for looks only. */
  readonly lowestFt: number | null;
  /** Rooms it shares a place with, by name. */
  readonly overlaps: readonly string[];
  readonly edges: readonly RoomEdge[];
}
export interface RoomMove {
  readonly room: RoomRef;
  /** Ship to ship: a turn and a move. */
  readonly matrix: Mat4;
}
/** What follows when rooms move. Everything else stays where it is. */
export interface FollowPlan {
  /** Corridors that stretch, each with its new run in its own frame. */
  readonly stretches: readonly { readonly room: string; readonly run: Run }[];
  /** Links that can't follow, why, where in the ship, and what is offered for a difference in height. */
  readonly gaps: readonly { readonly link: string; readonly why: GapReason; readonly at: Vec3; readonly offers: readonly ('slope' | 'stairs' | 'ladder' | 'lift')[] }[];
  /** Links that were gaps and close again. */
  readonly closes: readonly string[];
  /** Stairs and ladders that are built again between the moved floors. */
  readonly steps: readonly string[];
  /** Lifts with some of their stops moved. */
  readonly lifts: readonly string[];
}
export interface WallAt {
  readonly part: number;
  /** The surface's key, for a plain wall Drydock keeps. */
  readonly surface: string | null;
  readonly canCut: boolean;
  /** Why it can't be cut, in words. */
  readonly whyNot: string | null;
}
export interface EntranceDrop {
  /** How far the sill is over the ground when the ship has landed, on its gear or on its hull; null on a ship with nothing to stand on. */
  readonly groundFt: number | null;
  /** Where something stands in the way down. */
  readonly blocked: Vec3 | null;
}
/** What is tried in a bay: a ship read on its own, a box [width, length, height], or a vehicle, by the size of its parking spot's drawing until real sizes are known. */
export type BayCraft =
  | { readonly design: Design; readonly gear: DesignState['gear'] }
  | { readonly box: Vec3 }
  | { readonly vehicle: 'ground' | 'water' | 'space' | 'rocket' };
export interface BayTry {
  /** Its place at rest. Left out: the middle of the floor, facing out of the door; where that doesn't do, or the way in is in the floor or the ceiling, the place nearest the opening that does. */
  readonly rest?: Mat4;
  /** The way in, from outside to the rest. Left out: straight along the door's axis; through an opening in a floor or a ceiling, or over a barrier at its rim, through its middle, aside and down. */
  readonly way?: readonly Vec3[];
}
export type BayWhy = 'pivot-not-in-room' | 'no-floor' | 'starts-inside-hull' | 'door-shut-on-line' | 'line-blocked' | 'height-not-known';
/** Whether a craft fits a bay, by the game's rule and by Drydock's stricter one. */
export interface BayFit {
  /** The game follows the craft's pivot alone. `moors` is null with no gravity module: an atmosphere still gives gravity. */
  readonly game: { readonly joins: boolean; readonly rests: boolean; readonly moors: boolean | null; readonly why: readonly BayWhy[]; readonly pivotFt: number | null };
  /** The whole hull, 1 ft clear of everything. `alongFt`: how far along the way in the first hit is; null for none, or only at rest. */
  readonly hull: { readonly clear: boolean; readonly tightestFt: number; readonly at: Vec3 | null; readonly hits: readonly number[]; readonly alongFt: number | null };
  /** The size tried in its own frame, [width, length, height], for a drawing. A vehicle's height is the one it is tried at, less than its own. */
  readonly size: Vec3;
  /** Where it was tried at rest and the way in, for a drawing. A vehicle's are its stand-in's: the game parks it by its spot. */
  readonly rest: Mat4 | null;
  readonly way: readonly Vec3[] | null;
  readonly door: number | null;
  /** The bay's launchers, and whether each has a clear line out. */
  readonly launchers: readonly { readonly part: number; readonly clear: boolean }[];
  /** How many places on the floor were tried. With more than one and no clear answer none of them does, and this is the one that comes nearest to it. */
  readonly tried: number;
}
/** Why a fit is poor: drawing the space by hand is the better way then. */
export type FitTrouble = 'little-floor' | 'split-floors' | 'rough-floor' | 'leaky' | 'no-floor' | 'edge';
export interface FitResult {
  /** A closed shell for each level, in the room's frame. */
  readonly shells: readonly { readonly key: string; readonly faces: readonly Face[] }[];
  /** The levels whose floors are flat, as pieces that can be edited like drawn ones. */
  readonly pieces: readonly Piece[];
  /** How far the fitted floor is off the model's at most. */
  readonly floorErrorFt: number;
  /** The place on the model's floor that is as far off, in the room's frame; null where there is no floor or none of it is off. */
  readonly floorErrorAt: Vec3 | null;
  /** The share of the floor people can stand on that was kept, 0 to 1. */
  readonly keptShare: number;
  /** Places where the model had to be taken as closed. */
  readonly mended: number;
  readonly poor: readonly FitTrouble[];
  /** What it was made from, for keepFit: a label to hand on, never to read. */
  readonly madeFrom: string;
}
export interface FitStep {
  readonly done: number;
  readonly of: number;
  /** After the first step: a coarse fit, to show while the fine one is worked out. */
  readonly coarse?: FitResult;
}
export interface FitAsk {
  /** The room's frame (room to ship): people stand along its +z. Left out: the ship's own. */
  readonly frame?: Mat4;
  /** Those left out are FIT_DEFAULTS'. */
  readonly options?: Partial<FitOptions>;
}
export type LoadOf = { readonly room: RoomRef };
export interface SaveRoomOptions {
  /** Names every copy keeps as they are. */
  readonly shared?: readonly string[];
  /** The saved room to update; left out, the one all of whose rooms are named, else a new one. */
  readonly prop?: string;
  /** The ship the rooms are in; left out, they are the library's own. */
  readonly from?: { readonly design: Design; readonly companion: Companion };
}
export interface PlaceRoomOptions {
  readonly name?: string;
  /** False: plain rooms and parts that follow no library. */
  readonly linked?: boolean;
}
export interface SavedRoom {
  readonly prop: string;
  readonly name: string;
  readonly rooms: readonly { readonly key: string; readonly name: string }[];
  readonly shared: readonly string[];
  /** Parts that stand in it now and aren't saved with it yet. */
  readonly unsaved: readonly number[];
}
export interface RoomCopy {
  readonly placed: string;
  readonly prop: string;
  readonly name: string;
  readonly path: string;
  readonly rooms: readonly { readonly from: string; readonly room: string; readonly name: string; readonly own: readonly ('shape' | 'surfaces' | 'light' | 'rules')[] }[];
  /** The library's names to this copy's, for those that differ. */
  readonly names: Readonly<Record<string, string>>;
}
export interface RoomCost {
  /** Null for the rest of the ship. */
  readonly room: string | null;
  readonly triangles: number;
  readonly bytes: number;
  /** Of the game's memory limit, 0 to 1. */
  readonly share: number;
  readonly parts: number;
  readonly hidden: { readonly parts: number; readonly faces: number };
  readonly images: readonly { readonly slot: number; readonly bytes: number; readonly sharedWith: number }[];
  readonly drawnTimes: number;
}
export interface GameLoad {
  readonly walkedParts: number;
  readonly walkedFaces: number;
  readonly pathSegments: number;
  readonly parts: number;
  readonly bytes: number;
  /** Shares of what the game can take, 0 to 1. */
  readonly partsShare: number;
  readonly bytesShare: number;
}
export interface RoomDoes {
  readonly kind: UseKind;
  readonly parts: readonly number[];
  readonly name: string;
  /** What is wrong with it, in words. */
  readonly troubles: readonly string[];
}
/** How good a ship's crew paths are, over the trips from berths to stations. Compared field by field in this order; less is better, but for right angles. */
export interface PathScore {
  readonly unreached: number;
  readonly meanJoints: number;
  readonly shortLegs: number;
  readonly rightAngles: number;
  readonly totalFt: number;
  /** Trips over a path that runs into something, by the check path-through-solid. The game sends people that way all the same, so they aren't among `unreached`. No part of the order. */
  readonly stopped: number;
}
export interface ShipRoute {
  /** The route with no lift. */
  readonly walk: RouteExplanation;
  /** The same with the lifts crew ride; null when there are none. */
  readonly withLifts: RouteExplanation | null;
  /** The lifts the second one rides. */
  readonly lifts: readonly { readonly lift: number; readonly name: string }[];
  /** What the game would take, since it goes by the fewest segments; null when neither gets there. */
  readonly gameTakes: 'walk' | 'lift' | null;
  /** A lift or room for players only that would close the break, by name. */
  readonly playersOnly: string | null;
  /**
   * A door on the way that stays shut before whoever walks it: it doesn't open for someone who comes near, and the path through it isn't tied to
   * it. The game lays the route through it all the same, so `ok` is true.
   */
  readonly stoppedAt: number | null;
  /** The part a path on the way runs into, by the check path-through-solid. The game lays the route over that path all the same, so `ok` is true. */
  readonly runsInto: number | null;
  /** Sentences for the reader. None is a problem to clear. */
  readonly notes: readonly string[];
}
/** The berths and stations that can't be reached on foot and need this lift. With `players` crew don't ride it, so they are stranded. */
export interface LiftDependents {
  readonly lift: number;
  readonly players: boolean;
  readonly berths: number;
  readonly stations: number;
  readonly spots: readonly number[];
}
/** A check of the interior: what it finds, and the edit that mends it. */
export interface InteriorCheckInfo {
  readonly severity: Problem['severity'];
  readonly what: string;
  readonly fix: string | null;
}

// ------------------------------------------------------------------ light

/** What a bake is about: whole rooms, or faces. A room of a ship with no rooms record is named by one of its Room, Mesh or walked parts. */
export type BakeOn = readonly RoomRef[] | readonly UvSelection[];
export interface BakeRoomLightOptions {
  /** The faces that give light. Left out: those of the rooms with self-illumination of 0.5 or more (lightFaces). */
  readonly lights?: readonly UvSelection[];
  /** How strong the lights are, 0 to 10; 1 when left out. */
  readonly strength?: number;
  /** A little light off the floor, for faces that look down. On when left out. */
  readonly bounce?: boolean;
  /** Also set the rooms to Dim; Clear gives them their light back. Off when left out. */
  readonly dim?: boolean;
  /** Where a room's down isn't the ship's, the light the game would give it upright. On when left out. */
  readonly turned?: boolean;
}
/** Faces of one part. */
export interface FacesOfPart {
  readonly part: number;
  readonly faces: readonly number[];
}
export interface BakeStep {
  readonly done: number;
  readonly of: number;
}
/** What keeps a Dim room readable: a window whose inner side glows, or a seat in bright light. */
export interface DimFix {
  readonly kind: 'window' | 'seat';
  /** For applyDimFixes and removeDimFix. */
  readonly key: string;
  /** The window, or the stations. */
  readonly parts: readonly number[];
  /** Lines to draw in the ship, two points each. */
  readonly outline: readonly Vec3[];
  /** What it adds to the ship, or has added. */
  readonly cost: { readonly parts: number; readonly faces: number; readonly bytes: number };
  readonly note: string;
  /** The room has it already. */
  readonly made: boolean;
}
