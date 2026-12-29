// SPDX-License-Identifier: MIT
// What the page asks the document worker about the interior, and what it is told: one request ('interior') whose `ask`
// names the question, one event ('interiorFound'), and the figures that come beside a preview. A new question is a row in
// InteriorAsks, a function in the worker's file for its area (worker/interior/), and nothing else. Types and small pure
// functions alone: the worker and the page both import this.
import type * as api from '@drydock-soh/core/api';
import type { DragFigures, PlacedRoom, SnapPoints } from '@drydock-soh/core-rs';

/**
 * A room as the page names it: its key ('room-3'), or for one found in the ship that Drydock doesn't keep track of yet,
 * 'read:' and the lowest id of its parts.
 */
export type RoomId = string;

/** The room of a row. */
export function roomIdOf(row: Pick<api.RoomRow, 'key' | 'parts'>): RoomId {
  return row.key ?? `read:${row.parts.reduce((a, b) => Math.min(a, b), Infinity)}`;
}
/** The room as every edit and question takes it: its key, or a part of it. */
export function roomRefOf(id: RoomId): api.RoomRef {
  return isFound(id) ? Number(id.slice(5)) : id;
}
/** Whether Drydock doesn't keep track of the room yet: its first change asks (renderer/interior/room-edits.ts). */
export function isFound(id: RoomId): boolean {
  return id.startsWith('read:');
}

// ------------------------------------------------------------------ the answers

/** A room seen from above, in the ship's feet. */
export interface RoomPlan {
  /** Its floor seen from above, closed outlines without the first point again; a curved wall in short stretches. */
  readonly outlines: readonly (readonly api.Vec2[])[];
  readonly floorZ: number;
  readonly heightFt: number;
  readonly areaFt2: number;
  readonly twin: RoomId | null;
}
/** A room in the list. */
export interface RoomListRow extends api.RoomRow {
  readonly id: RoomId;
  /** What a click on them picks the room by: the parts Drydock keeps for it, and those its shape is made of. What stands in a room picks itself. */
  readonly own: readonly number[];
  /** Everything that moves with it, `own` among them. */
  readonly contents: readonly number[];
  /** The worst of its problems; null for none. */
  readonly worst: api.Problem['severity'] | null;
  /** What tells it from other rooms of its name, in words ("port, aft"); null when its name is its own. */
  readonly apart: string | null;
  /** Seen from above, for standing in it and the areas in the list; null for one with no floor to be seen, as a room for looks. */
  readonly plan: RoomPlan | null;
  /** Lightweight part-role IDs read directly from RoomRecord (no ownedStates geometry diffs). */
  readonly lining: readonly number[];
  readonly walked: readonly number[];
  readonly lights: readonly number[];
  /** True when a room has zero walkable space parts left (e.g. its RoomVoid was deleted). */
  readonly emptyWalked: boolean;
  /** True when the room owns or tracks any inner-wall lining mesh. */
  readonly hasInnerWalls: boolean;
  /** True when any managed part in RoomRecord.parts has whose === 'user' (no geometry diff). */
  readonly hasCustomParts: boolean;
  /** The room's actual .SoH GroupName (e.g. "Room 3" if drifted from display name "Room 1"). */
  readonly gameGroup?: string;
}
/** What every panel reads (InteriorState.view): asked once for each state of the design. */
export interface RoomsView {
  readonly rooms: readonly RoomListRow[];
  /** The heights the rooms' floors are at, the lowest first. */
  readonly floors: readonly api.RoomFloor[];
  /** The interior's problems, most important first. */
  readonly problems: readonly InteriorProblem[];
  /** What a lost companion took with it, in words; empty when nothing was lost. */
  readonly lost: readonly string[];
}
/** A problem as the Checks tab gets it: core's own, and its words as the user says them, shown while the game's parts are out of sight. */
export type ChecksProblem = api.Problem & {
  readonly said?: { readonly title: string; readonly detail: string; readonly fix: string };
  /** What the line under the view has of one of the interior's own problems: its rooms, its place, its joint and its ways out. */
  readonly about?: Pick<InteriorProblem, 'rooms' | 'at' | 'link' | 'mend'>;
};

export interface InteriorProblem {
  readonly problem: api.Problem;
  /** The rooms it is about. */
  readonly rooms: readonly RoomId[];
  /** Where Show me goes; null: the parts it names. */
  readonly at: api.Vec3 | null;
  /** The problem in one sentence with rooms, doors and stations by name and no part numbers; its title has the numbers. */
  readonly words: string;
  /** The joint it is about, by its key, whose panel has more to offer; null for none. */
  readonly link: string | null;
  /** The ways out of it, the first the one `problem.repair` names; none when only the user can mend it. A gap's are its offers (LinkView). */
  readonly mend: readonly Mend[];
}
/** A way out of a problem: the edit it is known by, whose name its button's words go by, and all it takes. */
export interface Mend {
  readonly by: string;
  readonly edits: readonly api.Edit[];
}
/** One part or surface Drydock keeps, as ownedStates gives it. */
export type OwnedState = ReturnType<typeof api.ownedStates>[number];
/** What a room costs the game as the design is, or as some edits would leave it. */
export interface RoomCost {
  readonly load: api.GameLoad;
  readonly ship: api.GameLoad;
  /** The parts a room's walked space is cut into, without those of its doorways: what makes a room a space for players. */
  readonly patches: number;
  /** Whether crew use the room then: core leaves one in many patches to players, unless the user has chosen. */
  readonly crew: boolean;
}
/** The picked room, as its panel shows it. A found room has no record and no owned parts. */
export interface RoomView {
  readonly id: RoomId;
  /** Its record; null for a found room, whose figures below are read from its parts. */
  readonly record: api.RoomRecord | null;
  readonly name: string;
  /** Width, length and height, in its own frame. */
  readonly size: api.Vec3;
  /** The middle of its floor, in the ship: what Position says and a typed one moves. */
  readonly middle: api.Vec3;
  readonly frame: api.Mat4;
  /** What its walls enclose, and where people can be: for a found room as they would be once Drydock keeps track of it. */
  readonly seen: api.Space;
  readonly walked: api.RoomRecord['walked'];
  /** Whether crew would use it as things are, and the rest its panel shows of a room with no record yet. */
  readonly now: Pick<api.RoomRecord, 'surfaces' | 'crew' | 'access' | 'crawl' | 'sight' | 'corridor'> & { /** Floor or ceiling has a picture of its own. */ readonly ownPictures: boolean; /** Its plain surfaces have one flat color and no texture. */ readonly flatColor: boolean; /** How the room meets closed Hull parts. */ readonly atHull: api.RoomHull; };
  readonly owned: readonly OwnedState[];
  readonly placed: PlacedRoom;
  readonly load: api.GameLoad;
}
/** What a platform's record says of it; null for any other room. `whole`: it reaches the walls all round, wherever they are. */
export function platformOf(r: api.RoomRecord | undefined): { readonly whole: boolean } | null {
  const p = r?.extra?.platform as api.PlatformMark | undefined;
  return p ? { whole: p.whole === true } : null;
}
/** What a room's panel shows of its record. */
export function nowOf(r: api.RoomRecord): RoomView['now'] {
  // Beside the record's own fields, as core keeps it for older versions (rust/src/companion/room_look.rs): the slots of floor and ceiling, 0 for the walls', and whether all of it is flat.
  const look = r.extra?.look as { readonly floor: number; readonly ceiling: number; readonly plain?: boolean } | undefined;
  const rawHull = r.extra?.atHull;
  const atHull: api.RoomHull = rawHull === 'cut' || rawHull === 'trim' ? rawHull : 'whole';
  return { surfaces: r.surfaces, crew: r.crew, access: r.access, crawl: r.crawl, sight: r.sight, corridor: r.corridor, ownPictures: !!(look?.floor || look?.ceiling), flatColor: look?.plain === true, atHull };
}
/** A link of a room, or of the ship. */
export interface LinkView {
  readonly key: string;
  readonly kind: api.RoomLink['kind'];
  /** The rooms it joins, by name; null for outside. */
  readonly names: readonly (string | null)[];
  readonly rooms: readonly (RoomId | null)[];
  /** Each end's place in the ship. */
  readonly at: readonly api.Mat4[];
  readonly gap: api.Gap | null;
  /** For a gap: what mends it. 'join' when its sides meet, 'way' when a way round is found; the rest for a height. */
  readonly offers: readonly ('join' | 'way' | 'slope' | 'stairs' | 'ladder' | 'lift')[];
  readonly planned: boolean;
  readonly crew: boolean;
  readonly part: number | null;
  /** The parts Drydock keeps for it. Asked for the whole ship it is empty, and so are a gap's offers but those for a height: they are worked out for one room's links. */
  readonly owned: readonly OwnedState[];
  /** Where a door, opening or window sits in the first room's wall; null for the others, for a gap, and in the whole ship's list. */
  readonly seat: JointSeat | null;
}
/** A joint's place in its wall, seen from inside the first room: its middle from the wall's left end and how long the wall is (null on a curved one), and its lowest edge over the floor. */
export interface JointSeat {
  readonly wall: { readonly alongFt: number; readonly ofFt: number } | null;
  readonly overFt: number;
}

/** What is to stand in a wall: a joint's kinds, a corridor's end, a lift's door, and an entrance in the hull. */
export type InWall = api.RoomLinkSpec['kind'] | 'corridor' | 'lift' | 'entrance';
/** Surface preference when probing a doorway or entrance: automatic, vertical wall only, or horizontal floor/ceiling hatch only. */
export type DoorwaySurface = 'auto' | 'wall' | 'hatch';
/** A place in a wall, as every joint is put there: worked out in the worker from what a click met. */
export interface Doorway {
  /** +z into the first room and +y up. On the floor's line in the doorway; a window's, an entrance's and a hatch's in the middle of its outline. */
  readonly at: api.Mat4;
  readonly outline: readonly api.Corner[];
  /** The first room; null for an entrance with no room behind it. */
  readonly from: RoomId | null;
  /** What is on the other side: a room, the outside, or null for neither (the hull's inside, say). */
  readonly to: RoomId | 'outside' | null;
  readonly names: readonly [string | null, string | null];
  /** The walls it goes through, and which can't be cut. */
  readonly walls: readonly api.WallAt[];
  /** In line with another door: from that one to here. */
  readonly line: readonly [api.Vec3, api.Vec3] | null;
  /** In the middle of its wall; `line` goes up there. */
  readonly middle?: boolean;
  /** In a floor or ceiling. */
  readonly hatch: boolean;
  /** For an entrance: the way down from its sill. */
  readonly drop: api.EntranceDrop | null;
  /** For an entrance with no room right behind it: the room that stands further in, by name; null for none. */
  readonly tooFar: string | null;
}
/** What `doorway` starts from: a place on a surface with the side it was seen from, or the parts that are the door already. */
export type DoorwayOn = { readonly at: api.Vec3; readonly normal: api.Vec3; readonly part: number | null } | { readonly parts: readonly number[] };
/** A place on a room's floor. */
export interface FloorAt {
  readonly room: RoomId;
  readonly name: string;
  readonly at: api.Vec3;
  readonly up: api.Vec3;
}
/** The craft tried in a bay. A file is held in the worker under a token (DocumentHost.holdImport); its design never joins the document. */
export type CraftAsk =
  | { readonly held: number; readonly gear: api.DesignState['gear'] }
  | { readonly box: api.Vec3 }
  | { readonly vehicle: 'ground' | 'water' | 'space' | 'rocket' };
/** The held ship as the ghost draws it, in its own frame: a flat triangle list with normals. */
export interface GhostShape {
  readonly name: string;
  readonly positions: Float32Array;
  readonly normals: Float32Array;
  readonly box: api.Box;
}
/** One end of a route: a place, or the crew spot of a part. */
export type RouteEnd = { readonly at: api.Vec3 } | { readonly part: number };
/** Something a room does. */
export interface RoomUse extends api.RoomDoes {
  /** For a station or a seat, what tells it from the others of its name in the room, in words ("port, aft"); null when nothing has to. */
  readonly apart: string | null;
}
/** What can be wrong with where an operator is: operatorNotes' own ids, one in a wall told apart by what holds them there. */
export type OperatorWrong = 'low' | 'noSeat' | 'offFloor' | 'noRoom' | 'inWall' | 'away' | 'hidden' | 'belowScreen' | 'belowWindow';
/** Where the one who works a station is. */
export interface OperatorNow {
  readonly part: number;
  /** A station and a turret keep a place of their own (setOperatorPlace); a console's goes with the part. */
  readonly of: 'station' | 'console' | 'turret';
  /** The hips of one who sits, the feet of one who stands. */
  readonly at: api.Vec3;
  readonly facing: api.Vec3;
  /** The part whose space holds them, by which the game knows the station's room; null in none. */
  readonly inside: number | null;
  /** Up there, as the game takes it from the room's gravity. */
  readonly up: api.Vec3;
  readonly seated: boolean;
  /** They look at the screen, whatever is moved; else the way they were turned. */
  readonly facesScreen: boolean;
  /** The screen's middle and the way square to it, to either side; null for a part with no flat face. */
  readonly screen: { readonly at: api.Vec3; readonly out: api.Vec3 } | null;
  /** How far `at` is over the floor; null in no room. */
  readonly overFloorFt: number | null;
  /** What is wrong with the place; `by`: what goes through them, in words. */
  readonly wrong: readonly { readonly what: OperatorWrong; readonly by: string | null }[];
}
/** A saved route (the companion's probes) as it goes now. */
export interface SavedRoute {
  readonly name: string;
  readonly ok: boolean;
  /** A lift is needed: information, never a problem. */
  readonly needsLift: boolean;
  readonly why: string | null;
}

/** Somebody who starts aboard: at a berth, or at a post of troops, citizens or animals. */
export interface CrewAt {
  /** Their berth or post. */
  readonly berth: number;
  /** Where they start, on the floor there; the up there, and the way their head or their face goes. */
  readonly at: api.Vec3;
  readonly up: api.Vec3;
  readonly facing: api.Vec3;
  readonly lies: boolean;
  /** Whether they are to work: crew, officers and troops at berths. The rest are aboard and that is all. */
  readonly works: boolean;
  /** The station they take, by the game's own rule, and where they work there; null for none. */
  readonly station: number | null;
  readonly to: api.Vec3 | null;
  /** Their way there; null when they start right at it, or have none. */
  readonly route: api.ShipRoute | null;
  readonly gets: boolean;
}
export interface CrewNow {
  readonly people: readonly CrewAt[];
  /** The paths and lifts they go by, end to end. */
  readonly ways: readonly (readonly [api.Vec3, api.Vec3])[];
}

// ------------------------------------------------------------------ the questions

/** Every question by name: what is asked, and its answer. The worker's file that answers is worker/interior/<area>.ts. */
export interface InteriorAsks {
  // rooms.ts
  rooms: { ask: object; answer: RoomsView };
  room: { ask: { readonly room: api.RoomRef }; answer: RoomView };
  /** How far from the hull people stop in a room from a hull part (roomSpace); null for any other room. Apart from `room`, as working it out may take a while. */
  hullSpace: { ask: { readonly room: api.RoomRef }; answer: api.RoomSpaceAs | null };
  /** The painted or hand-made surfaces lost with these surfaces, by name. */
  /** Everything a room holds, its own parts among them; a found one's as they will be once Drydock keeps track of it. */
  contents: { ask: { readonly room: api.RoomRef }; answer: readonly number[] };
  paintLost: { ask: { readonly room: api.RoomRef; readonly surfaces: api.RoomSurfaces; /** False: the walls copied from its hull part go. */ readonly innerWalls?: boolean }; answer: readonly string[] };
  /** The Checks tab's list with the interior in it: checkDesign's problems that no room answers, and the interior's own. */
  problems: { ask: { readonly checks: readonly api.Problem[] }; answer: readonly ChecksProblem[] };
  /** What every kept room takes of the ship, and last the rest of it (core's roomCosts). */
  roomCosts: { ask: object; answer: readonly api.RoomCost[] };
  // joints.ts
  lifts: { ask: object; answer: readonly api.LiftDependents[] };
  /** Every edge of a room's walked space, and what holds people there (roomEdges). */
  edges: { ask: { readonly room: api.RoomRef }; answer: readonly api.RoomEdge[] };
  // placing.ts
  /** `leave`: rooms on the move, whose own points are left out. */
  snaps: { ask: { readonly near: api.Box; readonly leave: readonly api.RoomRef[] }; answer: SnapPoints };
  /** A room for the closed space round a point that has none. */
  propose: { ask: { readonly at: api.Vec3 }; answer: api.RoomProposal };
  /** The closed Hull parts a point lies inside of: what the hull's own inside is made of there. */
  hullRound: { ask: { readonly at: api.Vec3 }; answer: readonly number[] };
  follow: { ask: { readonly moves: readonly api.RoomMove[] }; answer: api.FollowPlan };
  bay: { ask: { readonly room: api.RoomRef; readonly craft: CraftAsk; readonly how: api.BayTry }; answer: api.BayFit };
  ghost: { ask: { readonly held: number; readonly gear: api.DesignState['gear'] }; answer: GhostShape };
  // joints.ts
  /** The links of a room, or the ship's with null. */
  links: { ask: { readonly room: api.RoomRef | null }; answer: readonly LinkView[] };
  walls: { ask: { readonly at: api.Mat4; readonly outline: readonly api.Corner[] }; answer: readonly api.WallAt[] };
  /** The way round for a gap's corridor; null for none. */
  way: { ask: { readonly link: string }; answer: api.Run | null };
  entranceDrop: { ask: { readonly at: api.Mat4 }; answer: api.EntranceDrop };
  /**
   * Where something would stand in the wall at a place, or in the wall nearest to a place on a floor, up to `reachFt` away.
   * `outline`: standing on y = 0, or round the middle for a window and an entrance. `lineUpFt`: it moves this far at most to
   * be in line with another door, or with one of `beside`; null: not at all. Null: no room has a wall there.
   */
  doorway: { ask: { readonly of: InWall; readonly on: DoorwayOn; readonly outline: readonly api.Corner[]; readonly reachFt: number; readonly lineUpFt: number | null; readonly beside?: readonly api.Vec3[]; readonly surface?: DoorwaySurface }; answer: Doorway | null };
  /** Where two rooms can be joined: `door`, a place in walls they share, and `corridor`, a doorway of each that face each other best. */
  joining: { ask: { readonly rooms: readonly [api.RoomRef, api.RoomRef]; readonly outline: readonly api.Corner[] }; answer: { readonly door: api.Mat4 | null; readonly corridor: readonly [api.Mat4, api.Mat4] | null } };
  /** The room whose floor a place is on. */
  floorAt: { ask: { readonly at: api.Vec3; readonly up: api.Vec3 }; answer: FloorAt | null };
  // space.ts
  troubles: { ask: { readonly part: number; readonly faces: readonly api.Face[] }; answer: readonly api.VoidTrouble[] };
  /** What the ship (null) or a room costs the game. */
  load: { ask: { readonly of: api.LoadOf | null }; answer: api.GameLoad };
  /** What a room costs once `edits` are made; none: as it is. They run on a trial that is let go of. */
  cost: { ask: { readonly of: api.LoadOf; readonly edits: readonly api.Edit[] }; answer: RoomCost };
  /** The parts Drydock keeps for each of `owners`, rooms and links by their keys. */
  owned: { ask: { readonly owners: readonly string[] }; answer: readonly (readonly OwnedState[])[] };
  // people.ts
  uses: { ask: { readonly room: api.RoomRef }; answer: readonly RoomUse[] };
  solid: { ask: { readonly parts: readonly number[] }; answer: readonly api.Solidity[] };
  /** Every object that stops people, for the view's marks. */
  solids: { ask: object; answer: readonly number[] };
  /** Where who works this part is; null for a part nobody works. */
  operator: { ask: { readonly part: number }; answer: OperatorNow | null };
  /** Everybody aboard, with doors and lifts taken as `state` has them. */
  crew: { ask: { readonly state: api.DesignState }; answer: CrewNow };
  route: { ask: { readonly from: RouteEnd; readonly to: RouteEnd; readonly state: api.DesignState }; answer: api.ShipRoute };
  savedRoutes: { ask: object; answer: readonly SavedRoute[] };
  /** Where a fire control station or console fires from (firingPoint); refused for any other part. */
  firing: { ask: { readonly part: number }; answer: api.FiringPoint };
  /** How many path segments a room adds if crew use it. */
  crewSegments: { ask: { readonly room: api.RoomRef }; answer: number };
  pathScore: { ask: object; answer: api.PathScore };
  // light.ts
  /** What a bake there would go by: the faces that shine, what Dim light does there, whether every room is Dim already, and whether a bake is on any of it. */
  roomLight: { ask: { readonly on: api.BakeOn }; answer: { readonly lights: { readonly parts: number; readonly faces: number }; readonly notes: readonly string[]; readonly dim: boolean; readonly baked: boolean } };
  /** A slice of a bake worked out ahead: asked again until `done` is `of`, the edit then finds it done. */
  bakeStep: { ask: { readonly on: api.BakeOn; readonly opts: api.BakeRoomLightOptions }; answer: api.BakeStep };
  dimFixes: { ask: { readonly room: api.RoomRef }; answer: readonly api.DimFix[] };
  // look.ts
  /** For the view's look "As in game" on every tab: what needs the game's files, which only the worker has. */
  gameModels: { ask: { readonly commandScreens?: boolean }; answer: api.GameModels };
  /** `damage`: the share of the hull that is lost, 0 to 1. */
  gameScreens: { ask: { readonly alert: api.Alert | null; readonly damage: number; readonly seconds: number }; answer: api.GameScreens };
  gamePicture: { ask: { readonly file: string }; answer: api.GamePicture | null };
}
export type InteriorKind = keyof InteriorAsks;
/** A question as it is sent: its name and what it takes. */
export type InteriorAsk<K extends InteriorKind = InteriorKind> = { [Q in K]: { readonly kind: Q } & InteriorAsks[Q]['ask'] }[K];
/** The answer; core's refusal in its words; stale when the design there is no longer the one the page asked about. */
export type InteriorAnswer<K extends InteriorKind = InteriorKind> =
  | { readonly ok: true; readonly found: InteriorAsks[K]['answer'] }
  | { readonly ok: false; readonly refused: string }
  | { readonly ok: false; readonly stale: true };

// ------------------------------------------------------------------ beside a preview

/** What a preview brings besides its picture, worked out on the same trial. */
export interface PreviewWant {
  /** These rooms' figures: how they sit, what follows, what comes too near. */
  readonly rooms?: readonly api.RoomRef[];
  /** What this costs the game after the edits. */
  readonly load?: api.LoadOf;
  /** Where the operator of this station is after the edits. */
  readonly operator?: number;
  /** The walked parts the edits make or change, which the picture leaves out. */
  readonly walked?: true;
}
export interface PreviewFigures {
  readonly drag?: DragFigures;
  readonly load?: api.GameLoad;
  readonly operator?: OperatorNow | null;
  /** A flat triangle list in the ship for each. */
  readonly walked?: readonly Float32Array[];
}

// ------------------------------------------------------------------ fitting a walked space

/** A fit as the page shows it: its figures, its shells as a flat triangle list in the ship, and the pieces the edit takes. */
export interface FitShown {
  readonly floorErrorFt: number;
  readonly keptShare: number;
  readonly mended: number;
  readonly faces: number;
  readonly poor: readonly api.FitTrouble[];
  readonly pieces: readonly api.Piece[];
  readonly positions: Float32Array;
}
/**
 * The end of a 'fitWalked'. Ok: the worker keeps the fit (keepFit), so an edit with `{ seen: { kind: 'fit', of, options,
 * pieces } }` for the same parts finds it done. Stale when the design moved on, a newer fit took its place, or it was stopped.
 */
export type FitAnswer = { readonly ok: true; readonly fit: FitShown } | { readonly ok: false; readonly refused: string } | { readonly ok: false; readonly stale: true };
