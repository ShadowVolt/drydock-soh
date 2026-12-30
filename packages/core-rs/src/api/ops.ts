// SPDX-License-Identifier: MIT
// What each op of the module asks and answers: rust/src/api/ops, field for field. A field changed there is changed here.
// `T | null` is Rust's Option; a field marked `?` in an answer is left out when it has nothing.
import type { Handled } from '../wire';
import type { EdgeHolds, FollowPlan, RoomMove, RoomRef, SnapKind } from './types/interior';
import type { Alert, DoorButtons, EngineStreaks, GameModels, GamePicture, GameScreens, ShieldBubble, ShipState, ShownEffect } from './types/render/game';
import type { ShipLamps, ShipLook, ShipPicture } from './types/render/look';
import type { Allocation, Box, ChangeEvent, Companion, CompanionEdit, Design, Edit, Face, KnifeCut, LaidLayer, LayerTrouble, MeshElements, MirrorPlane, NoteWarning, Part, PixelDelta, Raster, UvLayer, UvSelection, Vec3 } from './types/api';

/** A laid-out mask and gradient by the numbers they were given under (`read.give`). */
export interface GivenLaid { readonly mask?: number; readonly fill?: number }

/** What a question is asked of: a document (the state it shows), a trial, a design (with the empty companion), or a design with its companion. ({ design } alone says that no companion was given: only a command's own `run` sends it, document.ts.) */
export type On = DocHandle | TrialHandle | Design | { readonly design: Design; readonly companion: Companion };
/** The bare objects of the two kinds that have no fields to read. */
export type DocHandle = Handled & { readonly doc?: never };
export type TrialHandle = Handled & { readonly trial?: never };

/** A state's label: equal for the same design and companion of one instance, and never read. A worker puts its run before it (`${run}.${mark}`), so that no mark from before a restart equals one after. */
export type Mark = string;
/** Who made a step (rust: Who): 0 the user, 1 Claude. */
export type Who = 0 | 1;
export const USER: Who = 0;
export const CLAUDE: Who = 1;

// ------------------------------------------------------------------ the change

export type How = 'step' | 'amend' | 'undo' | 'redo' | 'takenBack' | 'settled' | 'inPlace';
/** The bits of `ChangeRecord.what`. */
export const PART_CHANGED = Object.freeze({ shape: 1, normals: 2, uvs: 4, look: 8, header: 16, body: 32 });
/** What differs between two states: what a view has to do anew, and nothing more. */
export interface ChangeRecord {
  readonly how: How;
  readonly who: Who;
  /** Part ids. */
  readonly added: Uint32Array;
  readonly removed: Uint32Array;
  readonly changed: Uint32Array;
  /** By place in `changed`: what of the part is another, PART_CHANGED's bits. */
  readonly what: Uint8Array;
  readonly head: { readonly name: boolean; readonly images: boolean; readonly properties: boolean };
  /** The companion's sections that changed. */
  readonly companion: readonly CompanionKey[];
  readonly notes: readonly string[];
  readonly warnings: readonly NoteWarning[];
  readonly overlays: { readonly followed: readonly number[]; readonly unattached: readonly number[] } | null;
  /** The parts made for the other side of the ship (ChangeEvent.across); left out when there are none. */
  readonly across?: readonly number[];
}
export type CompanionKey =
  | 'stationSets' | 'probes' | 'references' | 'symmetry' | 'links' | 'sketches' | 'names' | 'hiddenFaces' | 'doors' | 'library' | 'props' | 'surface' | 'systems' | 'newPartType' | 'rooms' | 'groups' | 'folding' | 'drawings' | 'guide' | 'ignored' | 'firingPoints' | 'systemMarkers' | 'modPacks';
export type SectionKey = CompanionKey | 'cursor' | 'other' | 'unused';
/** A section as it is now; `value` left out when it is gone. The surface's leaves out `pixels` and `unsaved`, but in `read.companion`. */
export interface Section {
  readonly key: SectionKey;
  readonly value?: unknown;
}
/** The joined faces of a state for `mirror.load`, whose file can't hold them: the columns themselves, no section of the companion. */
export interface FacesSection {
  readonly key: 'faces';
  readonly value?: unknown;
}
/** `faces` joined faces of a mesh weren't found again: another program changed the ship since. `state` is null for a part without states. */
export interface FacesApart {
  readonly part: number;
  readonly state: number | null;
  readonly faces: number;
}
/** What another copy of the state needs to follow a change. Plain, so it crosses between threads. */
export interface Sent {
  /** The design's patch (SWITCH.md has its bytes); null when the design is the same. */
  readonly patch: Uint8Array | null;
  readonly sections: readonly Section[];
  readonly pixels: readonly PixelDelta[];
  /** The unsaved images made (base64 PNG) or dropped (null), by file. */
  readonly images: Readonly<Record<string, string | null>>;
}
export interface Answer {
  /** False: no step, and `event` still has the notes. */
  readonly changed: boolean;
  readonly record: ChangeRecord;
  /** The change in the old form. */
  readonly event: ChangeEvent;
  readonly mark: Mark;
  /** The marks a settle or a change in place replaced: before, and now. */
  readonly became: readonly (readonly [Mark, Mark])[];
  readonly undo: string | null;
  readonly redo: string | null;
  /** When asked for and something changed; left out all the same when memory has no room for it: the other copies load the whole again. */
  readonly sent?: Sent;
  /** What a host keeps of this ask to make the document again after a crash (rust: Keep). `ask`: whether it did anything. `whole`: where in it a design or a companion stood by its handle ("edits[2].args[0].design"), which dies with the module: keep its content there. */
  readonly keep: Keep;
  /** What live symmetry did, of an edit or an amend asked to follow. */
  readonly followed?: Followed;
}
export interface Keep {
  readonly ask: boolean;
  readonly whole: readonly string[];
}
/** `ran`: the parts rebuilt from their kept half. `skipped`: those a list with a withSymmetry of its own left out. `mirrored`: those with elements named on the far half, all of them or only some. */
export interface Followed {
  readonly ran: readonly number[];
  readonly skipped: readonly number[];
  readonly mirrored: readonly { readonly part: number; readonly all: boolean }[];
}

// ------------------------------------------------------------------ documents

/** A state as its two halves. Each object is the caller's to drop. */
export interface StateOut {
  readonly design: Design;
  readonly companion: Companion;
  readonly mark: Mark;
}
export interface OpenAsk {
  /** A file, with its companion's text (null: it has none); or `on`, a state that is there already. */
  readonly file: Uint8Array | null;
  readonly on: On | null;
  readonly companion: string | null;
  /** The companion file couldn't be read, whatever `companion` holds: nothing is ever given to write over it, and no text turns that off. */
  readonly unreadable: boolean;
  readonly trustUnsaved: boolean;
  readonly held: { readonly pixels: Readonly<Record<string, Raster>>; readonly images: Readonly<Record<string, string>>; readonly onDisk: readonly string[] } | null;
  readonly limits: { readonly steps: number | null; readonly geometry: number | null; readonly pixels: number | null } | null;
}
export interface OpenOut {
  readonly doc: DocHandle;
  readonly state: StateOut;
  readonly readable: boolean;
  readonly warnings: readonly string[];
  /** Where Join Flat Faces is offered; empty for a ship no other program changed. */
  readonly facesApart: readonly FacesApart[];
}
export interface EditAsk {
  readonly doc: DocHandle;
  readonly edits: readonly Edit[];
  readonly companion: CompanionEdit | null;
  /** Null: the edit's own. */
  readonly label: string | null;
  readonly who: Who;
  /** Follow live symmetry, linked copies and picks on the far half, as a hand edit does. */
  readonly follow: boolean;
  /** One edit alone is a list too: refused by its number and its name, as several are. Without it, in its own words. */
  readonly listed?: boolean;
  readonly send: boolean;
}
export interface MoveAsk { readonly doc: DocHandle; readonly send: boolean }
export interface OnlyDoc { readonly doc: DocHandle }
export interface SheetNotes {
  readonly notes: readonly string[];
  readonly uncommitted: readonly { readonly texture: string; readonly name: string; readonly why: string }[];
}
export type InPlaceAsk = { readonly doc: DocHandle; readonly send: boolean } & (
  | { readonly kind: 'renameReferences' | 'renameLibraryPaths'; readonly renamed: Readonly<Record<string, string>> }
  | { readonly kind: 'dropSavedSources'; readonly saved: Readonly<Record<string, { readonly file: string; readonly png: string }>> }
  | { readonly kind: 'loadPixels'; readonly pixels: Readonly<Record<string, Raster>>; readonly hashes: Readonly<Record<string, string>> }
  | { readonly kind: 'savedPixels'; readonly files: Readonly<Record<string, { readonly file: string; readonly sha256?: string }>>; readonly pixels?: Readonly<Record<string, Raster>>; readonly moved?: boolean; readonly sources?: Readonly<Record<string, string>> }
);
export interface FilesOut {
  readonly layers: readonly { readonly file: string; readonly sha256: string | null; readonly loaded: boolean; readonly changed: boolean }[];
  readonly offRecord: readonly string[];
  readonly layerFiles: readonly string[];
  readonly sourceFiles: readonly string[];
  readonly libraryPaths: readonly string[];
}

// ------------------------------------------------------------------ saves

export interface SaveOut {
  readonly save: number;
  readonly bytes: Uint8Array;
  readonly mark: Mark;
  /** False where the companion couldn't be read and none is begun anew. Undefined from a module older than `anew`. */
  readonly readable: boolean | undefined;
  readonly companionText: string | null;
  readonly companionTextOverExisting: string;
  readonly libraryRefs: readonly string[];
  readonly sourceNames: readonly string[];
  readonly unsaved: Readonly<Record<string, string>>;
  readonly layers: readonly { readonly file: string; readonly sha256: string | null; readonly png: Uint8Array | null }[];
  readonly layerNames: readonly string[];
  readonly sheets: SheetNotes | null;
  readonly pixels: Readonly<Record<string, Raster>> | null;
  readonly answer: Answer | null;
}
/** What a host wrote, by the name each file had in the save. */
export interface SaveDone {
  readonly doc: DocHandle;
  readonly save: number;
  readonly moved: boolean;
  readonly renamed: Readonly<Record<string, string>>;
  readonly written: Readonly<Record<string, string>>;
  readonly layers: Readonly<Record<string, { readonly file: string; readonly sha256: string }>>;
  readonly sources: Readonly<Record<string, string>>;
  readonly libraryPaths: Readonly<Record<string, string>>;
  readonly send: boolean;
}
export interface CompanionTexts {
  readonly companionText: string | null;
  readonly companionTextOverExisting: string;
}
/** Behind a design: nothing of Drydock's, a block that was read, a newer Drydock's, or one cut off or changed. */
export type BlockIs = 'none' | 'read' | 'newer' | 'damaged';
export interface OutsideAsk {
  readonly doc: DocHandle;
  readonly file: string;
  readonly png: Uint8Array;
  readonly how: 'auto' | 'use' | 'resample';
  readonly label: string;
  readonly into: { readonly texture: string; readonly layer: string; readonly mask: boolean | null } | null;
  readonly check: 'load' | 'tell' | 'doubt' | null;
  readonly only: string | null;
  readonly sources: Readonly<Record<string, Uint8Array>> | null;
  /** The last step took this same file in a moment ago: a new step takes its place. */
  readonly amend: boolean;
  readonly send: boolean;
}
export interface OutsideOut {
  readonly answer: Answer | null;
  readonly inPlace: Answer | null;
  readonly outside: readonly {
    readonly texture: string;
    readonly layer: string | null;
    readonly done: 'loaded' | 'same' | 'conflict' | 'differs' | 'unsure' | 'size' | 'unreadable' | 'unloaded';
    readonly because?: 'redo' | 'undone' | 'moved' | 'part' | 'ship';
    readonly size?: readonly [number, number];
    readonly mine?: true;
    readonly reason?: string;
    readonly commit?: true;
  }[];
}

// ------------------------------------------------------------------ drawing

/** The drawing arrays (SWITCH.md): the caller's own copies. */
export interface DrawArrays {
  readonly position: Float32Array;
  readonly normal: Float32Array;
  readonly uv: Float32Array;
  readonly paint: Float32Array;
  readonly glow: Float32Array;
  readonly shine: Float32Array;
  readonly effectUv: Float32Array;
  readonly effectInt: Float32Array;
  readonly drawnToFace: Int32Array;
  readonly drawnToTri: Int32Array;
  readonly triCounts: Uint32Array;
  /** `start` and `count` in corners. */
  readonly groups: readonly { readonly start: number; readonly count: number; readonly slot: number; readonly opacity: number; readonly glow: number; readonly own: boolean; readonly effect: number }[];
  readonly themed: number;
}
export interface DrawAsk { readonly on: On; readonly part: number; readonly state: number | null }
export interface WireEdges { readonly ends: Uint32Array; readonly faces: Int32Array }
export interface PackedTopology {
  part: number;
  points: Float64Array;
  edges: Uint32Array;
  faceStarts: Uint32Array;
  faceIds: Uint32Array;
  cornerStarts: Uint32Array;
  triangles: Uint32Array;
  /** For each stored face, the number of the face it is of: the lowest stored face of it. */
  face: Uint32Array;
  /** The faces' outlines end to end, by point: loop k is of face `loopFaces[k]` and runs from `loopStarts[k]` on. A face's outer loop comes first, then its holes. */
  loopFaces: Uint32Array;
  loopStarts: Uint32Array;
  loopPoints: Uint32Array;
  /** The edges inside faces, two points each: hidden until Show Triangles. */
  inner: Uint32Array;
}
/** The points, edges or faces a drag is about to move. */
export interface FoldsAsk { readonly on: On; readonly part: number; readonly elements: MeshElements }
/** The faces that fold as soon as those leave their plane, in the points of `draw.topology`. */
export interface FoldsShown {
  /** Their numbers, ascending. */
  readonly faces: Uint32Array;
  /** The creases, two points each. */
  readonly creases: Uint32Array;
  /** The triangles they are then cut into, three points each: face k's from triangle `starts[k]` on. */
  readonly starts: Uint32Array;
  readonly triangles: Uint32Array;
}
/** Points or edges about to slide; `side`: which way is ahead, as in slideElements. */
export interface SlideAsk { readonly on: On; readonly part: number; readonly elements: MeshElements; readonly side: Vec3 | null }
/** Where they can go, in the points of `draw.topology`: straight rails, each from where its point is. */
export interface SlideShown {
  /** Edges have two rails a point, the side of factors above 0 first; one that ends where it begins leads nowhere. Points have one for each of their edges. */
  readonly edges: boolean;
  /** The points that slide, ascending. */
  readonly points: Uint32Array;
  /** The rails of point k run from `starts[k]` on. */
  readonly starts: Uint32Array;
  /** By rail, where it ends: three numbers. */
  readonly to: Float64Array;
  /** By rail, the point it ends in; -1 for a place inside a face. */
  readonly ends: Int32Array;
  /** The place in `points` of the one `even` measures by. */
  readonly first: number;
}
/** What proportional editing starts from. */
export interface ReachAsk { readonly on: On; readonly part: number; readonly elements: MeshElements; /** Over the surface, not through space. */ readonly connected: boolean }
/** The knife's lines, finished or not. */
export interface KnifeAsk { readonly on: On; readonly part: number; readonly cut: KnifeCut }
/** The lines as they run over the surface. */
export interface KnifeShown {
  /** Three numbers a place, line after line: line k's from place `starts[k]` on. */
  readonly places: Float64Array;
  readonly starts: Uint32Array;
  /** By place, what it is on: 0 a point of the part, 1 an edge, 2 inside a face. */
  readonly on: Uint8Array;
  /** By place, 1 where the way on from it parts a face; 0 for a loose end and a line's last place. */
  readonly cuts: Uint8Array;
  /** Where a line can't go on, if anywhere: knifeCut would refuse. `after`: the point of that line it had passed last. `why`: words for the user. */
  readonly stop: { readonly line: number; readonly after: number; readonly at: Vec3; readonly why: string } | null;
}

// ------------------------------------------------------------------ questions

/** The bits of `PartTable.flags`. */
export const PART_FLAGS = Object.freeze({ hidden: 1, locked: 2, held: 4, drawn: 8, faces: 16, states: 32 });
/** Every part in file order, a column each. */
export interface PartTable {
  readonly id: Uint16Array;
  readonly type: Uint8Array;
  readonly flags: Uint8Array;
  /** Its place in `groups` and one more; 0 for none. */
  readonly group: Uint16Array;
  readonly groups: readonly string[];
  readonly triangles: Uint32Array;
  /** The faces the part itself stores (`part.faces`), of every part; 0 for one that keeps none. */
  readonly faces: Uint32Array;
  /** The triangles stored in those, where `triangles` is what the game draws of all it shows. */
  readonly stored: Uint32Array;
  /** The palette slots its shown faces show, a bit each. */
  readonly slots: Uint16Array;
  /** The surface effects its stored faces have, a bit each (effect 1 is bit 1). */
  readonly effects: Uint32Array;
}
export type Figure = 'box' | 'spread' | 'middle' | 'normal' | 'facing' | 'triangles';
/** A pick on one part; with neither list, all of it. `elements` as the hull edits take them. */
export interface Pick {
  readonly part: number;
  readonly state: number | null;
  readonly faces: readonly number[] | null;
  readonly elements: unknown;
}
export interface FiguresAsk {
  readonly on: On;
  readonly picks: readonly Pick[];
  readonly drawn: boolean;
  readonly want: readonly Figure[];
  readonly along: Vec3 | null;
}
export interface Figures {
  readonly box: { readonly min: Vec3; readonly max: Vec3 } | null;
  readonly spread: readonly [number, number] | null;
  readonly middle: Vec3 | null;
  readonly normal: Vec3 | null;
  readonly facing: Vec3 | null;
  readonly triangles: number | null;
}
export interface CornersAsk {
  readonly on: On;
  readonly part: number;
  /** By number; null for all of them. */
  readonly faces: readonly number[] | null;
}
export type Mixed<T> = T | 'mixed' | null;
export interface FinishValues {
  readonly count: number;
  readonly texture: Mixed<string>;
  readonly paint: Mixed<string>;
  readonly blend: Mixed<number>;
  /** Drydock's flat color with no texture, which nobody picked: texture, paint and blend read as none then. */
  readonly plain: Mixed<boolean>;
  readonly theme: Mixed<number>;
  readonly opacity: Mixed<number>;
  readonly shine: Mixed<number>;
  readonly reflectivity: Mixed<number>;
  readonly selfIllumination: Mixed<number>;
  readonly glow: Mixed<string>;
  readonly effect: Mixed<number>;
  readonly intensity: Mixed<number>;
}
/** Which stored face a face of the view's list is. */
export interface DrawnFace {
  /** Null for a part with no states. */
  readonly state: number | null;
  /** Its number in the part's own mesh, or in that state's. */
  readonly face: number;
  /** Every state's mesh matches this one face by face (triangle count and slot), so the number is the same face in each; never for a turret. */
  readonly sameInEvery: boolean;
}
/** One stored face's finish, as setFinish takes it (paint in the stored 16 bits), and the texture of the list it shows. */
export interface FaceFinish {
  readonly texture: string | null;
  /** The texture's name, empty for none. */
  readonly name: string;
  readonly paint: { readonly spec: number; readonly a: number; readonly r: number; readonly g: number; readonly b: number; readonly pad: number } | null;
  readonly colorTheme: number | null;
  readonly opacity: number;
  readonly shine: number;
  readonly reflectivity: number;
  readonly selfIllumination: number;
}
export interface PaletteRow {
  readonly shows: 'image' | 'library' | 'plate' | 'nothing';
  readonly library: number;
  readonly name: string | null;
  /** The picture's own number in this instance, for a cache; 0 for none. */
  readonly image: number;
  readonly size: readonly [number, number] | null;
  readonly depth: 1 | 8 | 32 | null;
  readonly bytes: number;
}
export interface UvUnit {
  readonly part: number;
  readonly state?: number;
  /** The mesh's own number in this instance, for a cache. */
  readonly mesh: number;
  readonly faces: Uint32Array;
  readonly starts: Uint32Array;
  readonly slots: Uint8Array;
  readonly effects: Uint8Array;
  readonly uv: Float64Array;
  readonly pos: Float64Array;
  readonly outline: Uint32Array;
  readonly outlineStarts: Uint32Array;
}
export interface UvDisplayItem { readonly sel: UvSelection; readonly geo: boolean; readonly figs: boolean; readonly seams: boolean }
export interface UvDisplayUnit {
  readonly part: number;
  readonly state?: number;
  readonly size: number;
  readonly faces: Int32Array;
  readonly geo?: { readonly corners: Uint16Array; readonly pos: Float32Array; readonly uv: Float32Array; readonly slots: Uint8Array };
  readonly figs?: { readonly has: Uint8Array; readonly px: Float64Array; readonly target: Float64Array; readonly stretch: Float64Array };
  readonly seams?: { readonly break: Float32Array; readonly marked: Float32Array; readonly cleared: Float32Array };
}

// ------------------------------------------------------------------ the interior, at every move of the pointer

/** By the numbers in `SnapPoints.kind`. */
export const SNAP_KINDS: readonly SnapKind[] = Object.freeze(['corner', 'wall', 'center', 'floor', 'hull'] as const);
/** By the numbers in `PlacedRoom.edges.holds`. */
export const EDGE_HOLDS: readonly EdgeHolds[] = Object.freeze(['hull', 'window', 'barrier', 'goes-on', 'open', 'no'] as const);
/** snapPoints' answer in columns. */
export interface SnapPoints {
  /** x, y, z of each. */
  readonly at: Float64Array;
  readonly kind: Uint8Array;
}
/** roomPlaced's answer in columns, with the room's key. */
export interface PlacedRoom {
  readonly room: string;
  /** x, y, z of each corner outside the hull. */
  readonly outsideHull: Float64Array;
  readonly lowestFt: number | null;
  readonly overlaps: readonly string[];
  readonly edges: {
    readonly key: readonly string[];
    readonly holds: Uint8Array;
    /** The part that holds it along its whole length, -1 for none. */
    readonly by: Int32Array;
    /** Six numbers each: its two ends. */
    readonly ends: Float64Array;
  };
}
/** What a drag shows beside the trial's picture. */
export interface DragFigures {
  readonly placed: readonly PlacedRoom[];
  readonly follow: FollowPlan;
  /** Rooms left in place that a moved one is now too near, by name. */
  readonly tooNear: readonly string[];
}

// ------------------------------------------------------------------ Preview (rust/src/preview/OUTLINE.md)

export type PreviewSetting = 'space' | 'ground' | 'air' | 'water';
/** 'above': the game's Top Down View, straight over the body with the way they face up in the picture. */
export type PreviewView = 'first' | 'third' | 'above';
/** First person's distance (ft, 0 to 10) and angle (degrees, 0 to 45), third person's (1 to 20, 0 to 60), and the height from above (75 to 2400) (rust: camera.rs Views). The game's own to begin with. */
export type PreviewViews = readonly [firstFt: number, firstDegrees: number, thirdFt: number, thirdDegrees: number, aboveFt: number];
export const PREVIEW_VIEWS: PreviewViews = Object.freeze([0, 0, 10, 20, 300] as const);
/** Whose body walks: null for the game's default human, else the user's own character as `PreviewCharacter.body` has it. */
export type PreviewBody = string | null;
/** What a character file of the game's (.chr) holds. */
export interface PreviewCharacter {
  /** The file as hex digits. */
  readonly body: string;
  /** Its eyes over the floor, standing, as the game's character screen says it. In the suit it wears in Preview they are a little higher. */
  readonly eyeFt: number;
  /** Its middle over the floor, standing, the higher of bare and in the suit: the place the game tests for gravity. */
  readonly middleFt: number;
  /** It has wings to fly with. */
  readonly flies: boolean;
}
export type PreviewPose = 'stand' | 'standWalk' | 'standRun' | 'crouch' | 'crouchCreep' | 'prone' | 'proneCreep' | 'sitOnGround' | 'sitOnGroundCreep' | 'jump' | 'ladder' | 'ladderClimb' | 'swim' | 'swimFast' | 'treadWater' | 'fly' | 'flyFast' | 'glide' | 'hover' | 'stationSit' | 'stationStand' | 'turretSit' | 'turretStand';
/** Which of the game's two sets of keys is in use: a rule of the walk asks for it (rust: wish.rs KeySet). */
export type PreviewKeys = 'classic' | 'modern';
/** What the user chooses. `powerOn` is Drydock's own switch, off unless they turn it on. */
export interface PreviewChoices {
  readonly setting: PreviewSetting;
  readonly powerOn: boolean;
  readonly view: PreviewView;
  /** Left out: PREVIEW_VIEWS. */
  readonly views?: PreviewViews | null;
  readonly body: PreviewBody;
  readonly keys: PreviewKeys;
  /** The ambient light of the stars at the ship's place in the galaxy, 0 to 1, for space alone; null while no place is known: the game's own .2 for a ship in no solar system. */
  readonly starlight: number | null;
}
/** The bits of a tick's held keys, in `preview.step`'s `held` and a recorded walk's `step`. */
export const PREVIEW_HELD = Object.freeze({ forward: 1, back: 2, left: 4, right: 8, up: 16, down: 32, run: 64, brake: 128, jump: 256, crouch: 512, brakeOrJump: 1024, level: 2048 });
/** What a press does, once (rust: wish.rs Does). */
export type PreviewDoes =
  | { readonly kind: 'use' | 'prone' | 'sit' | 'keep' | 'light' | /** All landing gear up or down. */ 'gear' }
  | { readonly kind: 'door' | 'lock'; readonly part: number }
  | { readonly kind: 'lift'; readonly part: number; readonly stop: string }
  | { readonly kind: 'lights'; readonly brighter: boolean };
/** Something in reach (rust: prompts.rs Prompt). */
export type PreviewPrompt =
  | { readonly kind: 'ladder' | 'onLadder' }
  /** E would sit down at this station. */
  | { readonly kind: 'station'; readonly part: number }
  | { readonly kind: 'door'; readonly part: number; readonly open: boolean; readonly locked: boolean; readonly jammed: boolean; readonly lift: number | null; /** Whether E would work it now. */ readonly byUse: boolean }
  | { readonly kind: 'lift'; readonly part: number; readonly stops: readonly string[]; readonly at: string }
  | { readonly kind: 'lights'; readonly room: string; readonly brighter: boolean; readonly darker: boolean };
/** CallTurboLift's answers (rust: lifts.rs Called). */
export type PreviewLiftCalled = 'there' | 'noDoorAtStop' | 'waits' | 'doorStuck' | 'broken' | 'moved' | 'opened' | 'doorBlocked';
/** Something that happened (rust: prompts.rs Said). */
export type PreviewSaid =
  | { readonly kind: 'door'; readonly part: number; readonly what: 'opened' | 'closed' | 'unjammed' | 'heldOpen' | 'locked' | 'willNotOpen' | 'willNotClose' | 'noSuchDoor' }
  | { readonly kind: 'lock'; readonly part: number; readonly locked: boolean | null }
  | { readonly kind: 'lift'; readonly part: number; readonly what: PreviewLiftCalled }
  /** `into`: where the ship is. `outsideHull`: the room they fell out of, when it lies outside the hull's shape: the game lets go of them there too. `hullVoid`: the Hull Void that is why. */
  | { readonly kind: 'leftShip'; readonly into: PreviewSetting; readonly outsideHull: string | null; readonly hullVoid: number | null }
  | { readonly kind: 'backAboard' | 'ladderBlocked' | 'noAir' }
  /** They float from here on: in `room`, whose gravity is set to none, or for null in the whole ship, for want of the gravity module. */
  | { readonly kind: 'weightless'; readonly room: string | null }
  /** The same in the whole ship, whose life support has the gravity module: it has a volume of 0, or is shot to pieces. */
  | { readonly kind: 'lifeSupportEmpty' | 'lifeSupportOut' }
  /** The ground was asked for, and there is no hull or gear to stand on: the ship is in the air. */
  | { readonly kind: 'noGround' }
  /** `asked` needs a room to stand in and the ship has none: it is `now`. */
  | { readonly kind: 'noRoom'; readonly asked: PreviewSetting; readonly now: PreviewSetting }
  /** All landing gear went down, or up (false); null when the ship has none. */
  | { readonly kind: 'gear'; readonly down: boolean | null }
  /** The ship hangs over the ground, as someone stands where it would come down. */
  | { readonly kind: 'heldUp' }
  | { readonly kind: 'hardHit'; readonly ftPerS: number }
  | { readonly kind: 'stationNotYet'; readonly part: number }
  | { readonly kind: 'roomsOverlap'; readonly rooms: readonly [string, string] };
/** The held keys of the helm, in `PreviewHands.steer` (rust: helm.rs Steer). */
export const PREVIEW_STEER = Object.freeze({ pitchUp: 1, pitchDown: 2, turnLeft: 4, turnRight: 8, rollLeft: 16, rollRight: 32, ahead: 64, back: 128, left: 256, right: 512, up: 1024, down: 2048, brakes: 4096, brakesAcross: 8192 });
/** The keys that press a control once, by the core's names (rust: `Panel::keys` in preview/panels/helm.rs and command.rs). One that the panel before the user hasn't got does nothing. */
export type PreviewPanelKey =
  | 'allStop' | 'throttleUp' | 'throttleDown' | 'throttleFull' | 'throttleFullBack' | 'moorings' | 'headlight' | 'navigationLights' | 'beacons' | 'strobes' | 'gear' | 'drive' | 'driveHold' | 'plant'
  | 'reference' | 'closeHullDoors' | 'hullDoor' | 'ftlEngage' | 'ftlSelect' | 'camera' | 'cameraNext' | 'cameraBefore'
  // The view of the three scopes: sensors, fire control and the transporter.
  | 'scopeUp' | 'scopeDown' | 'scopeLeft' | 'scopeRight' | 'scopeTop' | 'scopeToTarget' | 'scopeZoomIn' | 'scopeZoomOut' | 'scopeZoomNormal'
  | 'sensorsPower' | 'lockOn' | 'unlock' | 'scan'
  | 'bayNext' | 'bayBefore' | 'bayPowerLeast' | 'bayPowerMost' | 'bayPowerLess' | 'bayPowerMore' | 'fire'
  | 'transporterPower' | 'transporterWorld' | 'transporterRooms' | 'transporterSensors' | 'padsFewer' | 'padsMore' | 'beamFrom' | 'beamTo' | 'transporterCenter'
  // Engineer.
  | 'ftlPower' | 'ftlSetting' | 'turnTuneUp' | 'turnTuneDown' | 'turnTuneLeft' | 'turnTuneRight' | 'turnTuneHold' | 'accelerationTuneLeft' | 'accelerationTuneRight' | 'accelerationTuneHold'
  | 'plantTuneUp' | 'plantTuneDown' | 'plantTuneHold'
  | 'shieldsPower' | 'shieldsBalance'
  // Navigation's chart.
  | 'chartNeighbors' | 'chartNames' | 'chartRings' | 'chartWormholes' | 'chartLeft' | 'chartRight' | 'chartUp' | 'chartDown' | 'chartCenter' | 'chartToShip' | 'chartZoomIn' | 'chartZoomOut'
  // Power relay: the eight links shown, by number.
  | `supplier${1 | 2 | 3 | 4 | 5 | 6 | 7 | 8}` | `consumer${1 | 2 | 3 | 4 | 5 | 6 | 7 | 8}`
  // Surgery.
  | 'antidote' | 'antitoxin' | 'decontaminate' | 'defibrillate' | 'bandage' | 'physicalTherapy' | 'surgery' | 'conditionBefore' | 'conditionNext';
/** The scopes' and the other panels' keys that go on while held: their name is sent again every PREVIEW_KEY_REPEAT_MS until the key is up. All others count once each time they go down (DiControlInput's isStreaming). The helm's own are in helm.rs. */
export const PREVIEW_KEYS_REPEAT: ReadonlySet<PreviewPanelKey> = new Set<PreviewPanelKey>([
  'scopeUp', 'scopeDown', 'scopeLeft', 'scopeRight', 'scopeZoomIn', 'scopeZoomOut', 'bayPowerLess', 'bayPowerMore',
  'turnTuneUp', 'turnTuneDown', 'turnTuneLeft', 'turnTuneRight', 'accelerationTuneLeft', 'accelerationTuneRight', 'plantTuneUp', 'plantTuneDown',
  'chartLeft', 'chartRight', 'chartUp', 'chartDown', 'chartZoomIn', 'chartZoomOut',
]);
/** How often the game asks what is held: the client's loop aims at it (d_AtomControlTime, OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:280; src/lib/client/core/aumodel.cpp:334). A step of the page that took longer sends the name as often as it fits. */
export const PREVIEW_KEY_REPEAT_MS = 10;
/** What the one who sits does in a step (rust: stations.rs Hands). A place on the panel is 0 to 1 along its lower and its left edge. */
export interface PreviewHands {
  /** PREVIEW_STEER's bits. */
  readonly steer: number;
  /** The mouse's way since the last step as the helm's stick, right and down, in pixels times the game's sensitivity / 256: with the Modern keys, at the helm, unless the cursor is free or they look round. Else 0, 0. */
  readonly stick: readonly [number, number];
  /** Each click on the panel, with the cursor free: where the button came up. */
  readonly clicks: readonly (readonly [number, number])[];
  readonly keys: readonly PreviewPanelKey[];
  /** What the command seat they sit in is to become (PreviewSeat.chair). Left out: nothing new. */
  readonly becomes?: PreviewPanelKind | null;
  /** The trigger of the turret they man, held. Left out: no. Fire control's is its panel's 'fire'. */
  readonly fire?: boolean;
}
export type PreviewPanelKind = 'command' | 'engineer' | 'fireControl' | 'helm' | 'surgery' | 'navigation' | 'power' | 'sensors' | 'shields' | 'transporter';
/** Where the user sits. `panel`: its corners in the ship's frame, lower left, lower right, upper right, upper left as they see it, three numbers each; null where there is nothing to click. */
export interface PreviewSeat {
  readonly station: number;
  /** null for a turret. A command seat has the kind of the station it has become. */
  readonly kind: PreviewPanelKind | null;
  readonly panel: readonly number[] | null;
  /** In a command seat: what it can become, itself first, in the game's order, each with why it can't now or null. Empty in any other. */
  readonly chair: readonly PreviewChair[];
  /** At a command seat that shows itself: whether a remote camera is looked through; null where the ship has none, and at any other. */
  readonly camera: boolean | null;
}
/** `wrecked`: the seat is shot to pieces and stays as it is. `noStation`, `noBay`: the ship has none. `noCrew`: nobody sits at a station of the kind. */
export interface PreviewChair {
  readonly kind: PreviewPanelKind;
  readonly cannot: 'wrecked' | 'noStation' | 'noBay' | 'noCrew' | null;
}
/** The picture that a command console's large display is placed with (rust: render/game_models.rs). */
export const COMMAND_PICTURE = 'txCnCConsole.bmp';
/** A panel's picture that changed: RGBA, top row first. `kind` null: the lower display of every console, or the mission screens. Every station of the kind shows it. */
export interface PreviewPanel {
  readonly kind: PreviewPanelKind | null;
  readonly w: number;
  readonly h: number;
  readonly px: Uint8Array;
}
/** Something drawn before the user's eye, over everything (rust: preview/panels/marks.rs has the measure and what each field means). */
export interface PreviewMark {
  /** A place in the ship's frame its own places are counted from; null for the middle of the view. */
  readonly place: readonly number[] | null;
  /** It belongs to the head-up display: its alpha times the strength the user has set, 0 to 10 tenths, and none at 0. */
  readonly hud: boolean;
  readonly edge: number;
  readonly what:
    | { readonly kind: 'piece'; readonly picture: string; /** Four corners, two numbers each. */ readonly corners: readonly number[]; readonly uv: readonly number[] }
    | { readonly kind: 'line'; readonly ends: readonly number[] }
    | { readonly kind: 'text'; readonly words: string; readonly at: readonly number[]; readonly high: number };
  readonly color: readonly number[];
  readonly glows: boolean;
  readonly ahead: number;
  readonly behind: number;
}
/** What shows of the ship at work (rust: helm.rs Shows). `state` is one of the 3D view's own ship states. */
export interface PreviewShows {
  readonly state: 'rest' | 'flight' | 'warp' | 'wormhole+' | 'wormhole-' | 'wormhole0' | 'damaged' | 'shields';
  readonly hot: number | null;
  readonly alert: 'green' | 'yellow' | 'red';
  readonly power: boolean;
  readonly lights: { readonly head: boolean; readonly navigation: boolean; readonly beacons: boolean; readonly strobes: boolean };
}
/** What a frame has of the stations (rust: stations.rs Picture). */
export interface PreviewStations {
  readonly seat: PreviewSeat | null;
  readonly panel: PreviewPanel | null;
  readonly lower: PreviewPanel | null;
  /** What every Mission Status on a wall shows. */
  readonly mission: PreviewPanel | null;
  /** What the Life Support displays show, whenever any of it changes (rust: panels/lower.rs Reading): the display, the tile's column (0 off, 1 it goes through 1 to 4 in a second, 5 no power) and its row from the bottom, three numbers each. */
  readonly readings: Uint32Array | null;
  /** The globe in whose zone the ship is, its place in `PreviewWorld.globes`; null in open space. A World Map shows it. */
  readonly over: number | null;
  readonly marks: readonly PreviewMark[];
  /** The turrets that turned, and the turn and tilt of each, as `turretPose` takes them. */
  readonly turrets: Uint32Array;
  readonly turretPoses: Float64Array;
  /** Whenever any of it changes. */
  readonly shows: PreviewShows | null;
  /** The part of the ship that a shot of the turret the user mans would hit as the gun points now, null when it is clear. `marks` has a red cross where. */
  readonly stopped: number | null;
}
/** Something the crew set back that the user had set (rust: works.rs Undid). `system`: the game's number of the kind; `part` for those a ship can have several of. */
export interface PreviewUndid {
  readonly who: number;
  readonly at: number;
  readonly kind: 'shunt' | 'link' | 'overclock' | 'transporter';
  readonly system: number | null;
  readonly part: number | null;
  readonly shunt: number | null;
}
/**
 * Why crew don't do their duty now (rust: preview/duty.rs Kept has each). `who` is null for the whole ship. `system`: the game's number of the one that gets no power or isn't aboard, with 'dead';
 * `part`: the door, with 'jammedDoor'.
 */
export interface PreviewKept {
  readonly who: number | null;
  readonly kind: 'plantOff' | 'noFuel' | 'notCharged' | 'noEngineer' | 'waitsForCharge' | 'userHasIt' | 'dead' | 'savesFuel' | 'moored' | 'blind' | 'jammedDoor';
  readonly system: number | null;
  readonly part: number | null;
}
/**
 * How the ship lies and goes, in every frame (rust: flight.rs Flying). `ship` and `shipBefore`: from the ship's frame to the world's, 16 numbers row by row, at `now` and a tick before. **In doubles, and they stay so:** places are up to
 * 1e9 ft and more, so what is drawn of the world is first counted from the ship or the eye, and only then made a float.
 */
export interface PreviewFlying {
  readonly ship: Float64Array;
  readonly shipBefore: Float64Array;
  /** ft/s, in the ship's frame. */
  readonly speed: Float64Array;
  /** How thickly the specks of rock lie, 0 for none. */
  readonly specks: number;
  /** The warp tunnel's strength, 0 to .9, and how far it has turned, in radians. */
  readonly tunnel: number;
  readonly tunnelTurn: number;
  /** The drive leaves its trail. */
  readonly trail: boolean;
  /** Speed by safe speed; the hull's heat, 0 to 1; and the hits the game would have taken off by now, which are only counted. */
  readonly stress: number;
  readonly heat: number;
  readonly hits: number;
  readonly warns: 'tooFast' | 'damaged' | 'disintegrated' | 'buckling' | null;
  /** Its drive hasn't worked yet: anywhere but on the ground the ship is held where it was put for so long. */
  readonly held: boolean;
  /** Its moorings hold it, so it neither thrusts nor turns. */
  readonly moored: boolean;
  /** Its drive works and is set to Hold, so it stays where it is and doesn't answer the throttle. */
  readonly onHold: boolean;
}
/** What a globe's ground is colored by (rust: preview/land_look.rs GroundLook). Colors 0 to 1, as stored. */
export interface PreviewGroundLook {
  /** By their files in the texture library: rock, midland, lowland, coast, the sea's bottom. */
  readonly pictures: readonly string[];
  /** Of each picture, its mean color and the one it is turned to. */
  readonly mean: readonly (readonly number[])[];
  readonly palette: readonly (readonly number[])[];
  /** `terLook.x` and `terDry` of the game's shader. */
  readonly strength: number;
  readonly dry: number;
  /** Feet over the sea's level up to which the coast, the lowland and the midland lie. */
  readonly bands: readonly number[];
  /** The globe's highest ground, feet over the sea's level; 1 for one without frost. */
  readonly peak: number;
  /** `tint`: what the sea's picture is turned to, and how far. `overFt`: from pale to dark over so much water. */
  readonly sea: { readonly tint: readonly number[]; readonly shallow: readonly number[]; readonly deep: readonly number[]; readonly overFt: number } | null;
}
/** Where clouds stand over a globe (rust: preview/weather.rs WeatherMap). */
export interface PreviewWeather {
  readonly wide: number;
  readonly tall: number;
  /** Two a cell: the logarithms of the saturation pressure and the vapor's. The south pole's row first, longitude 0 on the left edge. */
  readonly logs: Float32Array;
  readonly logRh: number;
  readonly cloudScale: number;
  readonly color: readonly number[];
  /** Feet over the sea's level where the layer begins, and what 1 of its height measures. */
  readonly low: number;
  readonly lift: number;
  /** Turns of the globe a second: how the saturation runs, and the vapor. */
  readonly runs: readonly number[];
}
/** The stars, planets and moons (rust: world.rs World), in the world's frame, feet. Nothing in it moves. The ship began at `start`. */
export interface PreviewWorld {
  readonly stars: readonly { readonly name: string; readonly middle: readonly number[]; readonly radius: number; /** 0 to 255. */ readonly color: readonly number[] }[];
  readonly globes: readonly {
    readonly name: string;
    /** Its place in `stars`, and for a moon its planet's in `globes`. */
    readonly star: number;
    readonly round: number | null;
    readonly middle: readonly number[];
    /** From the world's frame to its own, a turn, row by row: poles on z. */
    readonly own: readonly number[];
    /** To its sea's level. */
    readonly radius: number;
    /** The air's density there; 0 for none. */
    readonly air: number;
    readonly sea: boolean;
    /** Its ground's five pictures, by their files in the texture library: heights, midland, lowland, coast, the sea's bottom. */
    readonly pictures: readonly string[];
    /** The air's color, 0 to 255. */
    readonly airColor: readonly number[];
    /** Percent of it under the sea; 0 while `planet` is off. */
    readonly water: number;
    /** Null while `planet` is off. */
    readonly look: PreviewGroundLook | null;
  }[];
  readonly start: readonly number[];
  /** The game's own land, coloring, air and clouds (rust: world.rs PLANET): the one switch. */
  readonly planet: boolean;
  /** What this world was made of, for `preview.tiles`. */
  readonly made: { readonly setting: PreviewSetting; readonly lowest: number };
}
/**
 * The ground and the sea to draw for an eye (rust: preview/ground.rs), in tiles of 33 by 33 points that meet without a gap. Every height drawn comes from here: the page works none out. A tile's key, shifted right by 28 without a sign,
 * is its globe's place in `PreviewWorld.globes`. Keys hold for one world: when `frame.world` comes, the page lets go of all its tiles.
 */
export interface PreviewGround {
  /** All to draw now, two numbers each: a tile's key and its cut, the place in `cuts` of the list it is drawn with. Whole at every moment, and of tiles alone that the page has or that are in `made`. */
  readonly show: Uint32Array;
  /** The keys of the new tiles. The arrays below have theirs one after the other in this order, each row of points from west to east and the rows from south to north. */
  readonly made: Uint32Array;
  /** The tile's middle, in the world's frame, in doubles: its points are counted from it. */
  readonly at: Float64Array;
  readonly ground: Float32Array;
  readonly normal: Float32Array;
  /** The game's texture coordinate, 1 for some 7 ft, less a multiple of 900: what repeats every 1, 30, 60 or 900 runs on from tile to tile and over the edges of the cube's faces. */
  readonly uv: Float32Array;
  /** One a point, 0 to 4: a place in the globe's `pictures`; between two, both are mixed. Empty in a world that is `planet`. */
  readonly lies: Float32Array;
  /** Three a point, and only in a world that is `planet`: feet over the sea's level, how much grows there and how much snow lies, 0 to 1. */
  readonly corners: Float32Array;
  /** Which of `made`, by their places in it, have a sea. */
  readonly wet: Uint32Array;
  /** For each of `wet`, over the same points, four numbers: the surface, counted as the ground, and how deep the water is, under 0 over land. Its normal is the way from the globe's middle. */
  readonly sea: Float32Array;
  /** How many points each of `made` has: 33 x 33, and after them those on craters' rims and shores. */
  readonly points: Uint32Array;
  /** The faces of tiles that a rim or a shore crosses, which no list of `cuts` fits: four numbers for each part, in the order of `faces`. The tile, by its place in `made`; which sides of a cut it goes by, and which of these are cut, both as bits; how many indices it has. A tile is drawn with those of its parts where cut & sides is the third number. */
  readonly parts: Uint32Array;
  readonly faces: Uint16Array;
  /** 16 lists of 6,144 indices, triangles counterclockwise from outside, for ground and sea alike, for tiles without `parts`. Given when `have` was empty, else empty. */
  readonly cuts: Uint16Array;
  /** It would be finer, had `most` allowed it: ask again. */
  readonly more: boolean;
}
/** An order of the ship's mission (rust: orders.rs ShipOrder). `to`: the star's place in `PreviewWorld.stars`, or the globe's in `globes`. The game's words in the list: 'Travel direct to X.', 'Orbit X.', 'Land on the surface of X.', 'Wait forever.' */
export type PreviewShipOrder = { readonly kind: 'travelDirect' | 'orbit' | 'landOn'; readonly to: number } | { readonly kind: 'stay' } | { readonly kind: 'attack' };
export interface PreviewListed {
  /** Its own for the run, for 'delete'. */
  readonly id: number;
  readonly order: PreviewShipOrder;
}
/** What the buttons of the Mission page do. 'new' takes the place of the whole list; a mission on hold stays on hold. */
export type PreviewChange =
  | { readonly kind: 'new' | 'add'; readonly order: PreviewShipOrder }
  | { readonly kind: 'delete'; readonly id: number }
  | { readonly kind: 'clear' | 'activate' | 'hold' | 'complete' };
export type PreviewUnitOrder = { readonly kind: 'stations' | 'stay' | 'takeCon' | 'releaseCon' } | { readonly kind: 'goToRoom'; readonly room: string };
/** Why the order that stands isn't carried out, or takes long (rust: orders.rs Lacks says when each holds). */
export type PreviewLacks = 'noPilot' | 'userFlies' | 'noNavigator' | 'userNavigates' | 'onHold' | 'noFuel' | 'notCharged' | 'noDrive' | 'noWarp' | 'warpTooWeak' | 'tooWeakToLift' | 'far' | 'mayNotLeave' | 'noCon' | 'noTarget' | 'byAPlanet';
/** The mission and what one can order now. It asks nothing of the clock: ask again while the window is open. */
export interface PreviewOrders {
  readonly now: number;
  readonly active: boolean;
  /** The one that stands is the first. */
  readonly orders: readonly PreviewListed[];
  /** Who has the con, by their place in the crew list. */
  readonly con: number | null;
  readonly lacks: readonly PreviewLacks[];
  /** The star whose system the ship belongs to. */
  readonly system: number;
  /** How far each is, in feet, to its middle; in the order of `PreviewWorld`. A parsec is 10 x 10,632.6 km. */
  readonly stars: readonly number[];
  readonly globes: readonly number[];
  /** Where Go To Room goes. */
  readonly rooms: readonly string[];
  /** A target with a crew of its own can be had, and so the order to attack it. */
  readonly enemies: boolean;
}
/** Where the ship is bound: a star's system, or a place by a globe. */
export type PreviewBound = { readonly kind: 'star' | 'globe'; readonly which: number };
/**
 * Something one of the crew says on the Crew channel. The game's sentences, X a name from `PreviewWorld`:
 * - 'answers', to a unit order, by the first of the group, `many` of several. Officers and crew: "Aye sir. I'll man a station." (We'll man stations.), "Aye sir. I'll move to X.", "Aye sir. I'll stay here."; an officer "Aye sir. I have the con." (We have),
 *   "Aye sir. You have the con."; crew "Sir, I'm not officer grade." (Sir, we're not officer material.), "Sir, I'm not in command. Is anyone in command?" (Sir, we're not in command. Aren't you in command?). Troops: "Yes sir. I'm manning the guns."
 *   (We're), "Yes sir. I'll move to X." (We're moving to X.), "Yes sir. I'm staying here." (We're), "Sir, I failed the Navy entrance exam." (Sir, we're just GIs. Maybe you'd rather we kill something for you.), "Sir, I'm not in charge." (we're).
 *   Passengers, one or many: "I'm not manning any station.", "I'll move to X, sounds fun.", "I'll stay here.", "I don't have the con. It was that other dude who looks just like me.", "I certainly hope you don't think I had it."
 * - 'reads', the officer reads the order out: "[navigator] plot a course direct to X. Best speed [pilot].", "[navigator] plot a course to X. Give me a standard orbit there [pilot].", "[navigator] plot a course to X. Put us on the planet's surface
 *   [pilot]. Look for a level site in daylight.", "[pilot] hold our position until further notice." With null for one of them: "Navigator", "Helmsman".
 * - 'done': the order as the list has it, then "Arrived, sir.", or without `found` "Destination world not here, sir."
 * - 'courseDirect': "Course laid direct to X." 'courseTo': "Plotting course to planet X." 'outerReaches': "We are approaching the outer reaches of the destination system." 'orbiting': "We are orbiting X." 'near': "We are in orbital proximity of X."
 * - 'warpOn': "Warp drive engaged, warp factor N, destination X." or without a destination "Warp drive engaged, warp factor N."
 * - 'warpOff': "Warp drive disengaged[ in X]. Switching to manoeuvre drive." (arrived), "Warp drive disengaged[ in X]. Make ready for full stop." (fullStop), the same with "This could get bumpy." (tooFast), "Warp drive disengaged in proximity to destination[ in X]. Plotting approach." (close).
 */
export interface PreviewLine {
  /** The ship's time, in ms. */
  readonly at: number;
  /** null: the ship itself. */
  readonly who: number | null;
  readonly what:
    | { readonly kind: 'answers'; readonly order: PreviewUnitOrder['kind']; readonly room: string | null; readonly many: boolean }
    | { readonly kind: 'reads'; readonly order: PreviewShipOrder; readonly pilot: number | null; readonly navigator: number | null; /** What an order to attack is against. */ readonly target: string | null }
    | { readonly kind: 'done'; readonly order: PreviewShipOrder; readonly found: boolean }
    | { readonly kind: 'courseDirect' | 'courseTo' | 'orbiting' | 'near'; readonly to: number }
    | { readonly kind: 'outerReaches' }
    | { readonly kind: 'warpOn'; readonly factor: number; readonly to: PreviewBound | null }
    | { readonly kind: 'warpOff'; readonly why: 'arrived' | 'fullStop' | 'tooFast' | 'close'; readonly to: PreviewBound | null }
    /** The officer strikes the order Attack off, and why. */
    | { readonly kind: 'attackOver'; readonly why: 'destroyed' | 'notHere' | 'yellow' | 'red'; readonly target: string | null }
    /** Of the other ship. `clock`: 1 to 12, seen from the bow; `high`: 1 for more than 30 degrees up, -1 for as far down. */
    | { readonly kind: 'contact'; readonly name: string; readonly rangeM: number; readonly clock: number; readonly high: number }
    | { readonly kind: 'contactLost' | 'lockedOn' | 'lockLost' }
    | { readonly kind: 'shields'; readonly up: boolean; readonly why: 'lowOnFuel' | 'inoperative' | 'ordered' }
    /** The ship's own lines, from here on. */
    | { readonly kind: 'stressed' | 'buckling' }
    /** `round`: the game's number of it. */
    | { readonly kind: 'away'; readonly target: string; readonly round: number; readonly count: number; readonly sort: 'missile' | 'rocket' | 'bomb' | 'shell' }
    /** `did`: a line for each effect of the shot, in hit points (rust: checks/rounds.rs WeaponEffect has the names). */
    | { readonly kind: 'hit'; readonly target: string; readonly crits: number; readonly did: readonly { readonly effect: string; readonly damage: number; readonly absorbed: number }[]; readonly destroyed: boolean };
}
/** The way to the next waypoint. `navPoint`: the game's screens write "Nav Point" and no name. `elsewhere`: in another system. `seconds` is 0 at rest. */
export interface PreviewArrives {
  readonly to: PreviewBound;
  readonly navPoint: boolean;
  readonly elsewhere: boolean;
  readonly seconds: number;
}
/** The picture after a step. Its arrays are laid out as api/ops/preview.rs `FrameOut` says. */
export interface PreviewFrame {
  readonly now: number;
  /** Where the ship is: the start that was asked for, or another ('noGround'), and once it flies, where it has come to. No choice of the user's. */
  readonly setting: PreviewSetting;
  /** In the ship's frame. For one outside (`parent`) both are in it as it lies now, so that the way between them is the way in the world. */
  readonly camera: Float64Array;
  readonly cameraBefore: Float64Array;
  readonly body: Float64Array;
  readonly pose: PreviewPose;
  readonly room: string | null;
  readonly parent: 'ship' | 'world';
  readonly gravity: boolean;
  readonly power: boolean;
  readonly stamina: number;
  readonly staminaMax: number;
  readonly doors: Uint32Array;
  readonly doorStates: Uint32Array;
  readonly lifts: Uint32Array;
  readonly liftStops: readonly string[];
  /** The gear whose state changed; all of it in the first frame. */
  readonly gear: Uint32Array;
  readonly gearStates: Uint32Array;
  /** Whether the gear is down; null for a ship without any. */
  readonly gearDown: boolean | null;
  /** The ground's height in the ship's frame, which changes as the ship rises or falls on its gear; null where there is none. */
  readonly ground: number | null;
  readonly flying: PreviewFlying;
  /** In the first frame, and when another start has put the ship elsewhere; else null. */
  readonly world: PreviewWorld | null;
  readonly rooms: Float64Array | null;
  /** The suit's light, null when it is off. */
  readonly light: Float64Array | null;
  /** The crew at each of their ticks since the last frame: none, one or two. */
  readonly crew: readonly PreviewPeople[];
  /** The user's own body, unless they look out of its eyes. */
  readonly you: PreviewPeople | null;
  /** Who is in the crosshair. */
  readonly person: PreviewPerson | null;
  readonly stations: PreviewStations;
  /** null while nothing of it is new. */
  readonly fight: PreviewFight | null;
  readonly prompts: readonly PreviewPrompt[];
  readonly said: readonly PreviewSaid[];
  /** What the crew have said since the last frame. */
  readonly told: readonly PreviewLine[];
  /** Null without a waypoint. */
  readonly arrives: PreviewArrives | null;
}
// ---- the fight (rust/src/preview/FIGHT.md, api/ops/fight.rs). Places of the world's frame are doubles, as in PreviewFlying.

/** From the user's ship as it lies when it is asked, level: range in meters, bearing in degrees clockwise from the bow. */
export interface PreviewPlace { readonly rangeM: number; readonly bearing: number }
export type PreviewSide = 'front' | 'back' | 'left' | 'right' | 'top' | 'bottom';
export type PreviewWhose = 'own' | 'target';
/** 'noSystemLeft': a hit found nothing undamaged to go to. */
export type PreviewEnded = 'structure' | 'noSystemLeft';
/** `system`: the game's number of the kind; `part` for those a ship can have several of. */
export interface PreviewWent { readonly system: number; readonly part: number | null; readonly hits: number }
/** The fight's part of a frame (FightOut has how the arrays are laid out). */
export interface PreviewFight {
  readonly rays: Float64Array;
  readonly rayRounds: Uint32Array;
  /** All that fly now, not only the new ones. */
  readonly flies: Float64Array;
  readonly flying: Uint32Array;
  readonly bursts: Float64Array;
  readonly burstShots: Uint32Array;
  /** Fire and acid that did damage. */
  readonly conditions: readonly { readonly ship: PreviewWhose; readonly acid: boolean; readonly went: PreviewWent; readonly ended: PreviewEnded | null }[];
  /** The user's ship and the target, when either changed. */
  readonly looks: readonly { readonly smokes: boolean; readonly burns: boolean; readonly acid: boolean; readonly stunned: boolean; readonly gone: boolean }[] | null;
  /** The list has changed: `preview.fight` has it. */
  readonly changes: number | null;
  /** By place in `rays` and `bursts`: how each looks. */
  readonly rayLooks: Float64Array;
  readonly burstLooks: Float64Array;
  /** What beams did where they ended, and each hit of a blast where it met a ship. */
  readonly splashes: Float64Array;
  /** The ship's time the places in `flies` are of. */
  readonly fliesAt: number;
  /** How the two stand, when that changed. */
  readonly stands: PreviewStands | null;
  /** Both ships' shields, 12 numbers, when they changed; the user's are there whenever their shields are up, with a target or without. */
  readonly sides: Float64Array | null;
  /** The target in every frame while it has a crew, and null else. `stands` is there whenever it moved, too. */
  readonly enemy: PreviewEnemy | null;
  /** The ship's time at which the user's ship would have been lost; the fight stands still until 'mend' while it is there. */
  readonly lost: number | null;
  /** The ship's time at which both ships were put out in open space for an enemy with a crew, which doesn't hunt near a planet; in every frame while that enemy is there. */
  readonly cleared: number | null;
  /** The ship's time at which another start took an enemy with a crew away, as every start is near a planet; in every frame until another target is loaded or this one removed. */
  readonly left: number | null;
}
/** The enemy as it moves (rust: fight/enemy.rs EnemyAt). `turrets`, `gear`: part ids of those that changed; `aims`: turn and tilt of each. The first frame has all. */
export interface PreviewEnemy {
  readonly flying: PreviewFlying;
  readonly turrets: Uint32Array;
  readonly aims: Float64Array;
  readonly gear: Uint32Array;
  readonly gearStates: Uint32Array;
  readonly shows: PreviewShows | null;
  /** Its cloak hides it from the user's ship: the game draws nothing of it then, and it is on no scope. */
  readonly hidden: boolean;
}
/** What the target does. 'fightsOn': attacks until it is badly hurt; 'attacks': breaks off when it is hurt; 'firesBack': fires at who did it harm; 'standsStill': nobody is aboard. */
export type PreviewBehaves = 'fightsOn' | 'attacks' | 'firesBack' | 'standsStill';
/** How the enemy is manned. Without an officer nobody aboard fires. */
export interface PreviewEnemyReport {
  readonly posture: 'offensive' | 'defendSelf' | 'defendArea' | 'berserk' | 'holdFire';
  readonly alert: 'green' | 'yellow' | 'red';
  readonly officer: boolean;
  readonly unmanned: readonly { readonly work: 'command' | 'engineer' | 'fireControl' | 'helm' | 'navigator' | 'powerRelay' | 'sensor' | 'shield' | 'turret'; readonly count: number }[];
  readonly attacks: boolean;
  /** As PreviewEnemy.hidden. */
  readonly hidden: boolean;
  /** Its cloak is on, seen or not; its shields are down meanwhile. */
  readonly cloaked: boolean;
}
/** `lies`: from the target's frame to the world's. `aim`, `middle` (of its bubble) and `radii` are in its own frame, in feet. `gain`: how strong its end is. */
export interface PreviewStands {
  readonly target: { readonly lies: Float64Array; readonly aim: Vec3; readonly radius: number; readonly middle: Vec3; readonly radii: Vec3; readonly gain: number } | null;
  readonly own: { readonly aim: Vec3; readonly radius: number } | null;
}
/** One hit; the pairs are the round's two effects, in hit points (rust: fight/hit.rs HitReport). */
export interface PreviewHit {
  readonly ship: PreviewWhose;
  readonly side: PreviewSide | null;
  readonly part: number | null;
  readonly shield: readonly number[];
  readonly armor: readonly number[];
  readonly damage: readonly number[];
  readonly crits: number;
  readonly went: readonly PreviewWent[];
  readonly sideDown: boolean;
  readonly stunnedMs: number | null;
  readonly setFire: boolean;
  readonly setAcid: boolean;
  readonly ended: PreviewEnded | null;
}
/** A line of the list (rust: fight/told.rs). `by`: the crew's number, null for the user. */
export interface PreviewShot {
  readonly id: number;
  readonly at: number;
  readonly ended: number | null;
  readonly gun: number;
  readonly by: number | null;
  /** Whose shot it is. */
  readonly ship: PreviewWhose;
  /** Which of the game's own rules made this an odd hit; not shown to the user. */
  readonly quirk: string | null;
  readonly round: number;
  readonly count: number;
  readonly quality: number;
  readonly came:
    | { readonly kind: 'under' | 'nothing' | 'tooFar' | 'dud' | 'stunned' | 'stayed' | 'shotDown' }
    /** A turret's beam that met what flew: the shot it is of. */
    | { readonly kind: 'stopped'; readonly flying: number }
    | { readonly kind: 'met'; readonly ship: PreviewWhose; readonly side: PreviewSide | null; readonly part: number | null }
    | { readonly kind: 'missed'; readonly chance: number };
  readonly hits: readonly PreviewHit[];
}
/** What came of all shots at the target there is, since it was loaded or both ships were repaired. `shots` counts those under way then, too; `under` are on their way now. `took`: what each side of its shield took, in hit points, in the order of `PreviewShipHurt.sides`. */
export interface PreviewTally { readonly shots: number; readonly met: number; readonly missed: number; readonly under: number; readonly took: readonly number[] }
export interface PreviewWhy {
  readonly kind: 'noWeapon' | 'noTarget' | 'stunned' | 'cloaked' | 'dead' | 'noCharge' | 'noRounds' | 'rearming' | 'cantTell' | 'holdFire' | 'outOfRange' | 'pastSensors' | 'sensorsOff' | 'behindBase' | 'turning' | 'blocked' | 'userHasIt' | 'bombs' | 'destroyed' | 'noOfficer' | 'unhurt' | 'hidden';
  /** What is in the way, with 'blocked', where it is known. */
  readonly part: number | null;
}
/** A gun of the user's ship against the target: who sits at it (the user, or one of the crew by their place, or nobody), and what keeps its shots from the target; null when it bears.
 * It is asked as if somebody were at it, so an unmanned gun says what it could do. For the crew's reach but where the user sits; a turret's beam by what it reaches, which isn't the crew's range for it. That they are told to hold fire isn't in it. */
export interface PreviewBears { readonly gun: number; readonly user: boolean; readonly who: number | null; readonly why: PreviewWhy | null }
export interface PreviewRefused { readonly gun: number; readonly why: PreviewWhy; readonly first: number; readonly last: number; readonly times: number }
export interface PreviewGun {
  readonly gun: number;
  readonly turret: boolean;
  readonly module: number;
  readonly round: number | null;
  readonly takes: readonly number[];
  readonly left: number | null;
}
/** A ship as the fight left it. `name`, `kind` and `at` are the target's alone. */
export interface PreviewShipHurt {
  readonly name: string | null;
  readonly kind: string | null;
  readonly at: readonly number[] | null;
  readonly structure: number;
  readonly structureHurt: number;
  readonly sideFull: number;
  /** `down`: seconds it stays scrambled. `stops`: while the shields are up it stops a shot (rust: hurt.rs Sides::holds). */
  readonly sides: readonly { readonly side: PreviewSide; readonly charge: number; readonly down: number; readonly stops: boolean }[];
  readonly systems: readonly { readonly system: number; readonly part: number | null; readonly most: number; readonly hurt: number }[];
  readonly onFire: boolean;
  readonly acid: boolean;
  readonly ended: PreviewEnded | null;
}
// ---- the fight estimate for the two ships of a run (rust: checks/fight.rs, api/ops/fight.rs estimate)

export interface PreviewEstimateSetup {
  readonly run: number;
  /** The distance to the target, in meters. */
  readonly rangeM: number;
  /** The target's speed against the user's ship, in meters a second. */
  readonly speedMs: number;
  /** The round each bay fires, by part id. */
  readonly rounds: Readonly<Record<number, number>>;
  /** The quality of the rounds; null takes each bay's own. */
  readonly roundsQ: number | null;
  readonly seed: number;
  readonly fights: number;
}
/** By when half of the simulated fights got there, and nine in ten; null when fewer ever did. */
export interface PreviewSpread { readonly half: number | null; readonly most: number | null; readonly unfinished: number }
export interface PreviewEstimate {
  /** In volleys; null for a target whose shields never stop a shot. */
  readonly shieldDown: PreviewSpread | null;
  readonly destroyed: PreviewSpread;
  readonly seconds: PreviewSpread;
  /** A share of 1, for one volley of the first energy bay. */
  readonly hitChance: number;
  /** One direct hit by each bay that fires no beam, lowest and highest. */
  readonly direct: readonly { readonly bay: number; readonly round: string; readonly onShield: readonly number[]; readonly onHull: readonly number[] }[];
  readonly left: readonly { readonly text: string; readonly effect: 'longer' | 'shorter' | 'either' }[];
  readonly idleBays: readonly number[];
  /** Why there is no estimate; the spreads then hold nothing. */
  readonly cantEstimate: string | null;
}
/** People at one moment (api/ops/preview.rs PeopleOut has how the arrays are laid out). */
export interface PreviewPeople {
  readonly now: number;
  /** How the ship lay at `now`, as `PreviewFlying.ship`: `at` is in its frame then. */
  readonly ship: Float64Array;
  /** 1 for one who stands in the world and not aboard: between two moments they are drawn there. */
  readonly outside: Uint32Array;
  readonly at: Float64Array;
  readonly bones: Float32Array;
  readonly rooms: Int32Array;
  readonly wears: Uint32Array;
  readonly jumped: Uint32Array;
}
/** Bones a person, and numbers a bone, in `PreviewPeople.bones`. */
export const PREVIEW_BONES = 61;
export type PreviewGoal = { readonly kind: 'station' | 'bunk' | 'door'; readonly part: number } | { readonly kind: 'room'; readonly room: string };
export type PreviewTrouble =
  | { readonly kind: 'stuck'; readonly part: number | null; readonly at: Vec3 }
  | { readonly kind: 'noWay'; readonly to: PreviewGoal; readonly part: number | null }
  | { readonly kind: 'liftWaits' | 'doorShut' | 'stationTaken'; readonly part: number }
  | { readonly kind: 'liftFailed'; readonly part: number; readonly what: PreviewLiftCalled }
  | { readonly kind: 'tooLong'; readonly to: PreviewGoal }
  | { readonly kind: 'noStation' | 'leftShip' };
/** A row of the crew list (rust: preview/crew/list.rs). Times are the ship's, in ms. */
export interface PreviewPerson {
  readonly who: number;
  readonly role: 'officer' | 'crew' | 'troop' | 'passenger';
  /** From 1 among those of the role, in berth order. */
  readonly number: number;
  /** What the game calls them: "LTJG Kelaro", and as a superior calls them, "Lieutenant JG Kelaro" (rust: preview/crew/names.rs). */
  readonly name: string;
  readonly called: string;
  readonly berth: number;
  readonly doing: { readonly kind: 'at' | 'waitsForLift'; readonly part: number } | { readonly kind: 'goingTo'; readonly to: PreviewGoal } | { readonly kind: 'looks' | 'naps' | 'stays' };
  readonly room: string | null;
  readonly troubles: readonly { readonly what: PreviewTrouble; readonly first: number; readonly last: number; readonly times: number; readonly over: boolean }[];
}
export type PreviewOutfit = 'suit' | 'uniform';
/** API 1.3 outfit enum code: 0 civilian, 1 uniform, 2 vacsuit, 3 armor, 4 workwear. */
export type PreviewOutfitKind = 0 | 1 | 2 | 3 | 4;
/** A person's skin (rust: figure/mod.rs Skin, SkinLook). */
export interface FigureSkin {
  readonly pos: Float32Array;
  readonly normal: Float32Array;
  readonly uv: Float32Array;
  readonly shine: Float32Array;
  readonly top: Float32Array;
  readonly bone: Uint8Array;
  readonly weight: Float32Array;
  readonly faces: Uint32Array;
  readonly skin: string | null;
  readonly clothes: string | null;
  readonly clothesOffsetWear: Float32Array;
  readonly skinOffset: Float32Array;
  readonly glow: Float32Array;
  readonly seeThrough: boolean;
  readonly materialTag?: string;
}
/** API 1.3 multi-archetype build result (`figure.archetype`). */
export interface FigureArchetypeOut {
  readonly speciesKey: string;
  readonly outfitKind: PreviewOutfitKind;
  readonly skinType: number;
  readonly skinFamily: number;
  readonly mappedFromDna4: boolean;
  readonly mask: string;
  readonly skins: readonly FigureSkin[];
  readonly restBones: Float32Array;
  readonly hipHeight?: number;
  readonly jointPivots?: Float32Array;
  readonly torsoBack?: number;
  readonly torsoWaist?: number;
  readonly neckCount?: number;
  readonly headCount?: number;
  readonly legPairs?: number;
  readonly armPairs?: number;
  readonly hasWings?: boolean;
  readonly hasArms?: boolean;
  readonly tailCount?: number;
  readonly bodyCarriage?: number;
  readonly shelled?: boolean;
  readonly walksOnHands?: boolean;
  readonly torsoThick?: number;
  readonly backUpRad?: number;
  readonly isUprightBiped?: boolean;
  readonly nativePoseFrames?: number;
  readonly nativePoses?: Float32Array;
  readonly headPivot: Float32Array;
  readonly footOfNeck: Float32Array;
  readonly hasNeck: boolean;
}
export interface PreviewEntered {
  readonly run: number;
  readonly began: 'here' | 'outside' | 'lookedInto' | 'station' | 'firstRoom';
  readonly beganPart: number | null;
  /** Parts the running ship doesn't have: hidden while it runs. */
  readonly dropped: readonly number[];
  /** Where each lift's car stands at each of its stops: from where the ship's drawing has it (the stop the design stores), row by row. */
  readonly liftCars: readonly { readonly lift: number; readonly stop: string; readonly place: Float64Array }[];
  /** The design has no hull yet: its rooms hold the user, where the game would let them fall out. */
  readonly noHull: boolean;
  readonly litParts: Uint32Array;
  readonly litRooms: Uint32Array;
  /** The lights a frame's `rooms` gives, by name. Those that begin with U+0001 are no rooms (rust: light.rs FIXED, WINDOW_OF). */
  readonly rooms: readonly string[];
  readonly notYet: readonly string[];
  readonly frame: PreviewFrame;
}

// ------------------------------------------------------------------ the tools' own

/** What following live symmetry did to some edits: the parts rebuilt, in the order first named; those a call's own withSymmetry left out; those with elements named on the far half, `all` of them or only some. */
export interface Followed {
  readonly ran: readonly number[];
  readonly skipped: readonly number[];
  readonly mirrored: readonly { readonly part: number; readonly all: boolean }[];
}
/** `done` and then `more` are the edits. With `now`, the state `done` leaves before the rebuild, `done` is as an earlier call made it, and `mirrored` what that said. */
export interface StepAsk {
  readonly on: On;
  readonly done: readonly Edit[];
  readonly more: readonly Edit[];
  readonly mirrored: Followed['mirrored'];
  readonly now: On | null;
}
/** What the edits become, told by what is not as given: `picked` with elements mirrored, `inner` as they run in the wrapper, and the first argument of each wrapper round them. */
export interface StepOut {
  readonly picked: readonly { readonly at: number; readonly edit: Edit }[];
  readonly inner: readonly { readonly at: number; readonly edit: Edit }[];
  readonly symmetry: unknown;
  readonly linked: unknown;
  readonly followed: Followed;
}
/** `reshaped`: those of `changed` whose own faces have other corners. `head`: the design's fields but its parts, by name, and 'props' for its properties apart from the hull volume. */
export interface Between {
  readonly added: readonly number[];
  readonly removed: readonly number[];
  readonly changed: readonly number[];
  readonly reshaped: readonly number[];
  readonly head: readonly string[];
}

// ------------------------------------------------------------------ what a design's object reads

export interface PartsOut {
  readonly id: Uint16Array;
  readonly type: Uint8Array;
  /** 0 list, 1 quad, 2 state, 3 path. */
  readonly kind: Uint8Array;
  readonly rev: Float64Array;
  /** The number of its faces' mesh, 0 for a part with none of its own. */
  readonly mesh: Float64Array;
  /** Which of the fields that may be missing it has: 1 storedType, 2 readVersion. */
  readonly has: Uint8Array;
}
/** A design but for its parts, and but for what is long: each by its number in this instance (`Rev`), 0 for none, and read when it is asked for. */
export interface DesignHeadOut {
  readonly designType: 1 | 2;
  readonly id: number;
  readonly name: string | null;
  readonly archId: number;
  readonly archName: string | null;
  readonly verState: number;
  readonly typeVersion: number;
  readonly pre: Uint8Array;
  readonly tail: Uint8Array;
  /** The palette. `image`: the picture's number (rust: Png.rev). */
  readonly slots: readonly { readonly texLibId: number; readonly image: number; readonly imageName: string | null }[];
  /** The list of parts' number. */
  readonly parts: number;
}
/** What a companion's object is made from: `sent` is what differs from `have[base]`, or from the empty companion for null. */
export interface CompanionOut {
  /** The one of `have` with the most sections in common, the first of several. */
  readonly base: number | null;
  /** `mirror.diff`'s of the two, with no patch. */
  readonly sent: Omit<Sent, 'patch'>;
  /** The layer files and the unsaved images, each in the order the companion has them: what differs doesn't say it. */
  readonly files: readonly string[];
  readonly images: readonly string[];
}

export type StackOut =
  | { readonly why: string }
  | { readonly why: null; readonly drawer: number; readonly w: number; readonly h: number; readonly count: number };

/** Why a structure doesn't suit the ship as it is (rust: api/ops/ship.rs). Finalize refuses the first two; the others are odd and taken. */
export type StructureUnfit = 'noFtlDrive' | 'noFtlVolume' | 'hasFtl' | 'lands';
export interface ShipPage {
  readonly name: string;
  /** As plain text. */
  readonly description: string;
  /** The game's numbers as stored: one the dialog can't show too. The orientations are null in a design of a version that stores none. */
  readonly structure: number;
  readonly streamlining: number;
  readonly landing: number | null;
  readonly orbit: number | null;
  readonly structures: readonly { readonly name: string; readonly value: number; readonly unfit: StructureUnfit | null }[];
  /** The structure that suits the ship when the one it has doesn't; null when it does. */
  readonly instead: number | null;
  /** The ship at each streamlining, all else as it is; `structureHits` null when they can't be worked out. */
  readonly streamlinings: readonly { readonly name: string; readonly streamline: number; readonly massHullKg: number; readonly massKg: number; readonly structureHits: number | null }[];
}

/** Every op of the main module but `abi.*`, `format.*`, `kernels.*` and `api.*`. */
// ------------------------------------------------------------------ parts against each other, and against reference pictures (rust: api/ops/shapes.rs)

/** A fault where `part` meets `of`. Feet, in the ship's coordinates. */
export interface JoinFault {
  /** A thin sheet or spike that sticks out, small points through a surface, or faces of the two in one plane over each other. */
  readonly kind: 'tongue' | 'teeth' | 'same-plane';
  /** The part that sticks out; of two in one plane, the lower number. */
  readonly part: number;
  readonly of: number;
  readonly at: Vec3;
  /** Its length, its width, and how far it stands out (0 in one plane). */
  readonly sizeFt: Vec3;
  readonly box: Box;
  /** How many teeth; 1 for the others. */
  readonly count: number;
}
export interface JoinTold { readonly fault: JoinFault; /** The same fault on the other side of the ship, or at a linked copy. */ readonly also: readonly { readonly part: number; readonly of: number; readonly at: Vec3 }[] }
export interface JoinsTold {
  /** After an edit, the faults it made; else all of the ship's. The largest first. */
  readonly added: readonly JoinTold[];
  /** Faults that were there before the edit: gone, and still there on the parts it changed. */
  readonly resolved: number;
  readonly known: number;
  /** Pairs of parts not looked at, as it would have taken too long. */ readonly left: number;
  /** Parts whose joins aren't looked at at all: Hull parts that aren't closed (after an edit, those it opened); of two asked for, each that is no closed Hull part or isn't drawn. */
  readonly skipped: readonly number[];
}
export interface JoinPlace {
  readonly at: Vec3;
  /** The feet a close picture shows from bottom to top. */
  readonly showFt: number;
  /** The way from the place out to an eye, for a picture from each side it can be seen from: one or two. */
  readonly from: readonly Vec3[];
  readonly box: Box;
  /** How far the two are apart there, 0 where they meet. */
  readonly gapFt: number;
  /** Lines over their faces that lie in one plane. */
  readonly marks: readonly (readonly Vec3[])[];
}
/** A plane by a point on it and the way it faces: the section is seen from the side `normal` points to. */
export interface PlaneAsk { readonly at: Vec3; readonly normal: Vec3 }
/** `points`: [right, up, right, up, ...] along the plane's u and v, feet from the ship's origin: on a plane across an axis, the ship's own numbers. */
export interface SectionLoop { readonly points: Float64Array; readonly closed: boolean; readonly hole: boolean }
export interface SectionPart { readonly part: number; readonly loops: readonly SectionLoop[]; readonly areaFt2: number }
/** Two neighbors in a section: `ft` is the narrowest gap, or how deep one lies in the other, from `from` to `to`; `standsOut` is the part whose surface is `outFt` beyond the other's. */
export interface Relation {
  readonly kind: 'gap' | 'touch' | 'overlap';
  readonly a: number;
  readonly b: number;
  readonly ft: number;
  readonly from: Vec3;
  readonly to: Vec3;
  readonly loops: readonly SectionLoop[];
  readonly areaFt2: number;
  readonly standsOut: number | null;
  readonly outFt: number;
  /** How far the other one stands out too, elsewhere or another way; 0 for none. */
  readonly otherOutFt: number;
}
export interface ShipSection {
  readonly plane: { readonly at: Vec3; readonly u: Vec3; readonly v: Vec3; readonly normal: Vec3 };
  readonly parts: readonly SectionPart[];
  readonly relations: readonly Relation[];
  /** Pairs of parts near each other not looked at, as there are too many. */
  readonly left: number;
}
/** A reference picture with its place in the ship: a ReferencePlane's, and its file's bytes. */
export interface LaidPicture { readonly png: Uint8Array; readonly origin: Vec3; readonly u: Vec3; readonly v: Vec3; readonly widthFt: number; readonly name: string }
/** Two parts at a point: `ft` below 0 is how deep they lie in each other. Without a point asked for, `outAt` is where the one stands out the most, and `inside` the one wholly inside the other. */
export interface Apart { readonly at: Vec3; readonly onA: Vec3; readonly onB: Vec3; readonly ft: number; readonly standsOut: number | null; readonly outFt: number; readonly outAt: Vec3 | null; readonly inside: number | null }
export interface PartVolumes {
  /** Null for a part that isn't closed. */
  readonly parts: readonly { readonly part: number; readonly m3: number | null }[];
  readonly shared: readonly { readonly a: number; readonly b: number; readonly m3: number }[];
  readonly togetherM3: number;
  readonly twiceM3: number;
}

// ------------------------------------------------------------------ mods' displays (rust/src/interior/display_tags.rs, preview/mod_ship.rs, api/ops/displays.rs)

/** A kind of display that a mod has: over a level face, or on the face. */
export interface DisplayKind { readonly kind: string; readonly hologram: boolean }
/** Why a part with a tag shows nothing (rust: display_tags.rs Refused; the mod API's api/manifest.md, Tags). 'many' never comes from the core: the page says it, which knows where the viewer is and opens the nearest first. */
export type TagRefused = 'version' | 'form' | 'pack' | 'kind' | 'other' | 'unpainted' | 'bent' | 'outline' | 'tilted' | 'many';
/** A part whose group name has a tag. */
export interface TaggedFace {
  readonly part: number;
  /** 0 where it couldn't be read. */
  readonly version: number;
  /** Of a tag of a pack's own; else null. */
  readonly pack: string | null;
  /** Empty where it couldn't be read: refused for its version or its form. */
  readonly kind: string;
  /** 0 for none. */
  readonly look: number;
  readonly high: boolean;
  readonly scale100: number;
  /** Raise height above the face in tenths of a foot (`-f<2-3 digits>`, 0 for none; API 1.2). */
  readonly raise10?: number;
  /** Force hologram presentation (`-holo`; API 1.2). */
  readonly holo?: boolean;
  /** It rises out of its plate while a player sits at the nearest command station. */
  readonly up: boolean;
  /** From the face's frame to the ship's, feet, row by row (rust: display_tags.rs Face has the frame). Empty where it is refused. */
  readonly toShip: Float64Array;
  readonly widthFt: number;
  readonly heightFt: number;
  /** A hologram, or one that rises: the display's own frame has the axes of the ship and only the place of `toShip`. Else it is the face's. */
  readonly level: boolean;
  /** Null for a face that can be a display. */
  readonly refused: TagRefused | null;
}
/** `part`: 0 where a ship has only one of the kind. `at`: feet, in the ship's frame, null where no part says where it sits. Numbers as in the mod API (OsmSystem, OsmStation, OsmContact). */
export interface PreviewModSystem { readonly kind: number; readonly part: number; readonly left: number; readonly at: Vec3 | null }
export interface PreviewModStation { readonly part: number; readonly kind: number; readonly who: number; readonly at: Vec3 }
export interface PreviewModContact { readonly id: number; readonly kind: number; readonly stance: number; readonly flags: number; /** Feet, in the ship's frame. */ readonly at: Vec3; readonly name: string; readonly line: string }
export interface PreviewModHit { readonly at: Vec3 | null; readonly shield: boolean; readonly severity: number; readonly flags: number }
export interface ModTaggedPartInfo { readonly part: number; readonly partType: number; readonly isRoom: boolean; readonly min: Vec3; readonly max: Vec3; readonly group: string }
export interface ModPartMaterialRef { readonly texIndex: number; readonly colorTheme: number | null; readonly opacity: number; readonly emissive: number; readonly rgba: readonly [number, number, number, number] }
export interface ModPartMesh { readonly positions: Float32Array; readonly normals: Float32Array; readonly uvs: Float32Array; readonly indices: Uint32Array; readonly materialRef: ModPartMaterialRef }
/** The running ship as a mod sees it: OsmShipState, and what else the API tells of a ship. Numbers and bits are the API's (api/osm.h there). */
export interface PreviewModShip {
  readonly has: number;
  readonly alert: number;
  readonly on: number;
  readonly fitted: number;
  readonly structure: number;
  readonly worstSystem: number;
  readonly fuel: number;
  readonly capacitor: number;
  /** Front, back, left, right, top, bottom: the share of what a side can hold now. */
  readonly shields: readonly number[];
  readonly sensorRangeFt: number;
  readonly speedFps: number;
  /** Preview has no name for the ship beside its design's: both are the same. */
  readonly name: string;
  readonly design: string;
  readonly forward: Vec3;
  readonly up: Vec3;
  readonly velocityFps: Vec3;
  readonly altitudeFt: number;
  readonly gravityFps2: number;
  readonly inAtmosphere: boolean;
  readonly ftlState: number;
  readonly ftlCharge: number;
  readonly ftlPowerNeed: number;
  readonly ftlDest: string;
  readonly targetId: number;
  readonly targetRangeFt: number;
  /** `-1` unless `OSM_TARGET_HAS_SHIELD` bit (131072) is set in `has`. */
  readonly targetShieldAvg: number;
  readonly targetStance: number;
  readonly baysTotal: number;
  readonly baysReady: number;
  readonly turretsTotal: number;
  readonly turretsReady: number;
  readonly incomingMissiles: number;
  readonly lastHit: PreviewModHit | null;
  /** All it has, damaged or not: hull, hold and fuel first, then the consoles and the rest, always in one order. */
  readonly systems: readonly PreviewModSystem[];
  /** By part id. */
  readonly stations: readonly PreviewModStation[];
  /** The nearest first. */
  readonly contacts: readonly PreviewModContact[];
  /** 0: none to be had; 1: the user sits at the sensors; 2: what is around the ship. */
  readonly source: 0 | 1 | 2;
  readonly aboard: boolean;
  /* API 1.3 trailing metadata (`has & 4194304`). `shipStructure` is distinct from `structure`. */
  readonly crewCapacity?: number;
  readonly empireId?: number;
  readonly dominantSpecies?: string;
  readonly shipStructure?: number;
  readonly shipFlags?: number;
  readonly tradeRangeFt?: number;
  readonly parkSpacecraft?: number;
  readonly repairSecs?: number;
  readonly cargoUsed?: number;
  readonly cargoCap?: number;
  readonly parentShip?: number;
  readonly toParent?: Float64Array;
}
/** API 1.3 static walk-geometry snapshot types (`preview.modWalk`, `preview.serverActors`). */
export interface PreviewWalkRoom {
  readonly roomId: number;
  readonly name: string;
  readonly roomType: number;
  readonly access: number;
  readonly gravityType: number;
  readonly gravityUp: Vec3;
  readonly air: number;
  readonly lightState: number;
  readonly sunlit: number;
  readonly bboxMin: Vec3;
  readonly bboxMax: Vec3;
}
export interface PreviewWalkFloor {
  readonly roomId: number;
  readonly partId: number;
  readonly kind: number;
  readonly normal: Vec3;
  readonly planeD: number;
  readonly min: Vec3;
  readonly max: Vec3;
  readonly vertOffset: number;
  readonly vertCount: number;
}
export interface PreviewWalkBarrier {
  readonly partId: number;
  readonly tiedPart: number;
  readonly normal: Vec3;
  readonly planeD: number;
  readonly min: Vec3;
  readonly max: Vec3;
  readonly vertOffset: number;
  readonly vertCount: number;
}
export interface PreviewWalkEdge {
  readonly edgeId: number;
  readonly edgeKind: number;
  readonly fromRoom: number;
  readonly toRoom: number;
  readonly partId: number;
  readonly p0: Vec3;
  readonly p1: Vec3;
  readonly access: number;
  readonly open: number;
  readonly locked: number;
  readonly liftId: number;
  readonly stopIndex: number;
  readonly stopName: string;
  readonly gravityUp: Vec3;
}
export interface PreviewWalkSpot {
  readonly spotId: number;
  readonly spotKind: number;
  readonly roomId: number;
  readonly partId: number;
  readonly pos: Vec3;
  readonly facing: Vec3;
  readonly posture: number;
  readonly occupied: number;
  readonly gravityUp: Vec3;
  readonly berthType: number;
  readonly flags: number;
}
export interface PreviewServerActor {
  readonly atomId: number;
  readonly parentKind: number;
  readonly parentHandle: number;
  readonly pos: Vec3;
  readonly yaw: number;
  readonly speed: number;
  readonly npcRole: number;
  readonly stationId: number;
  readonly posture: number;
  readonly speciesKey: string;
  readonly chroma: number;
  readonly flags: number;
}
export interface PreviewWalkRoomGrid {
  readonly roomId: number;
  readonly right: Vec3;
  readonly forward: Vec3;
  readonly up: Vec3;
  readonly originU: number;
  readonly originV: number;
  readonly cellSize: number;
  readonly width: number;
  readonly height: number;
  readonly walkable: readonly number[];
  readonly heights: Float32Array;
}
export interface PreviewModWalk {
  readonly shipStructure: number;
  readonly rooms: readonly PreviewWalkRoom[];
  readonly edges: readonly PreviewWalkEdge[];
  readonly spots: readonly PreviewWalkSpot[];
  readonly floors: readonly PreviewWalkFloor[];
  readonly floorVerts: Float32Array;
  readonly barriers: readonly PreviewWalkBarrier[];
  readonly barrierVerts: Float32Array;
  readonly roomGrids: readonly PreviewWalkRoomGrid[];
  readonly serverActors: readonly PreviewServerActor[];
}

export interface Ops {
  'doc.open': { ask: OpenAsk; answer: OpenOut };
  'doc.edit': { ask: EditAsk; answer: Answer };
  'doc.amend': { ask: EditAsk; answer: Answer | null };
  'doc.settle': { ask: { readonly doc: DocHandle; readonly what: 'commitSheets' | 'settleHullVolume'; readonly only?: readonly string[]; readonly who: Who; readonly send: boolean }; answer: { readonly answer: Answer | null; readonly sheets: SheetNotes } };
  'doc.undo': { ask: MoveAsk; answer: Answer | null };
  'doc.redo': { ask: MoveAsk; answer: Answer | null };
  'doc.takeBack': { ask: MoveAsk; answer: Answer | null };
  'doc.history': { ask: OnlyDoc; answer: { readonly steps: readonly { readonly label: string; readonly who: Who }[]; readonly at: number; readonly marks: readonly Mark[] } };
  'doc.stateAt': { ask: { readonly doc: DocHandle; readonly index: number }; answer: StateOut | null };
  'doc.state': { ask: OnlyDoc; answer: StateOut };
  'doc.cursor': { ask: { readonly doc: DocHandle; readonly at: Vec3 | null }; answer: { readonly at: Vec3; readonly moved: boolean } };
  'doc.inPlace': { ask: InPlaceAsk; answer: Answer | null };
  'doc.files': { ask: OnlyDoc; answer: FilesOut };
  'doc.tidy': { ask: OnlyDoc; answer: { readonly dropped: number; readonly more: boolean } };
  'trial.make': { ask: { readonly on: On; readonly edits: readonly Edit[]; readonly companion: CompanionEdit | null; readonly follow: boolean }; answer: { readonly state: TrialHandle; readonly mark: Mark; readonly changed: boolean; readonly record: ChangeRecord; readonly event: ChangeEvent } };
  'mirror.load': { ask: { readonly file: Uint8Array; readonly sections: readonly (Section | FacesSection)[]; readonly pixels: Readonly<Record<string, Raster>>; readonly images: Readonly<Record<string, string>> }; answer: StateOut };
  /** The section `faces` that goes to `mirror.load` beside the file of this state; null when it has no joined face. */
  'mirror.faces': { ask: { readonly on: On }; answer: FacesSection | null };
  'mirror.patch': { ask: { readonly on: On; readonly sent: Sent }; answer: StateOut };
  'mirror.diff': { ask: { readonly before: On; readonly after: On }; answer: Sent };
  'save.begin': { ask: { readonly doc: DocHandle; readonly forDisk: boolean; readonly include: readonly string[]; /** Where the companion couldn't be read: write one of the session's own, at a path that has none (`save.done` then makes the document readable). */ readonly anew?: boolean; readonly whole: boolean; readonly send: boolean }; answer: SaveOut };
  'save.text': { ask: SaveDone; answer: CompanionTexts };
  'save.done': { ask: SaveDone; answer: Answer | null };
  'save.drop': { ask: { readonly doc: DocHandle; readonly save: number }; answer: null };
  'save.bytes': { ask: { readonly doc: DocHandle; readonly version: 1 | 2 }; answer: Uint8Array };
  'save.loadLayers': { ask: { readonly doc: DocHandle; readonly files: Readonly<Record<string, Uint8Array | 'missing' | 'many'>>; readonly send: boolean }; answer: { readonly answer: Answer | null; readonly trouble: readonly LayerTrouble[]; readonly loaded: readonly string[]; readonly older: readonly string[] } };
  'save.takeOutside': { ask: OutsideAsk; answer: OutsideOut };
  'save.recovery': { ask: OnlyDoc; answer: { readonly bytes: Uint8Array; readonly companionText: string | null; readonly leftOut: readonly ('textures' | 'props' | 'library' | 'layers')[] } };
  /** Where the design ends in a file, from its first ten bytes; null for what is no design's file. */
  'inside.end': { ask: { readonly head: Uint8Array }; answer: number | null };
  /** What is behind the design in a file (rust: companion/block.rs), from the design's end on. `text` names no place outside the ship's folder. */
  'inside.read': { ask: { readonly tail: Uint8Array }; answer: { readonly is: BlockIs; readonly text: string | null } };
  /** The block that goes behind a design. `recovery`: the text as it is, and not compressed; else it loses the folders of the user's PC. */
  'inside.block': { ask: { readonly text: string; readonly recovery: boolean }; answer: Uint8Array };
  /** A file's text with the places the PC's own copy of it has for the same libraries. */
  'inside.withPlaces': { ask: { readonly text: string; readonly copy: string }; answer: string };
  /** A design read from a file with what its companion's text holds (rust: companion/inside.rs take_in): for a design beside the open document. */
  'inside.takeIn': { ask: { readonly design: Design; readonly text: string }; answer: { readonly design: Design; readonly companion: Companion; readonly readable: boolean; readonly warnings: readonly string[]; readonly facesApart: readonly FacesApart[] } };
  /** The companion's text as a save has it: with the design's joined faces, and the 3D cursor the companion has (`withCursor`). */
  'inside.beside': { ask: { readonly design: Design; readonly companion: Companion }; answer: string };
  /** A design's file with its joined faces behind it, for one that goes somewhere without its companion. `loadDesign` reads it too, without the faces. */
  'inside.bytes': { ask: { readonly design: Design; readonly version: 1 | 2 }; answer: Uint8Array };
  /** The design of such bytes, or of a whole ship file. */
  'inside.design': { ask: { readonly bytes: Uint8Array }; answer: Design };
  /** A recovery copy's text of the design as a page has it, when its worker is lost. */
  'inside.text': { ask: { readonly on: On; readonly cursor: Vec3; readonly layers: readonly string[] }; answer: { readonly text: string; readonly leftOut: readonly ('textures' | 'props' | 'library' | 'layers')[] } };
  'draw.list': { ask: { readonly on: On }; answer: Uint32Array };
  'draw.part': { ask: DrawAsk; answer: DrawArrays | null };
  'draw.faces': { ask: { readonly faces: readonly Face[]; readonly slots: readonly number[] }; answer: DrawArrays };
  'draw.toPoint': { ask: DrawAsk; answer: Int32Array | null };
  'draw.wire': { ask: DrawAsk; answer: WireEdges | null };
  'draw.topology': { ask: DrawAsk; answer: PackedTopology | null };
  'draw.folds': { ask: FoldsAsk; answer: FoldsShown | null };
  'draw.slide': { ask: SlideAsk; answer: SlideShown | null };
  'draw.reach': { ask: ReachAsk; answer: Float64Array | null };
  'draw.knife': { ask: KnifeAsk; answer: KnifeShown | null };
  'draw.flatSurface': { ask: { readonly on: On; readonly part: number; readonly face: number }; answer: Uint32Array | null };
  'ask.partTable': { ask: { readonly on: On }; answer: PartTable };
  'ask.figures': { ask: FiguresAsk; answer: Figures };
  'ask.corners': { ask: CornersAsk; answer: Float64Array };
  /** What the game's Design Properties dialog holds of a ship, and what each choice would mean for it; null for a building or a design whose properties can't be read. */
  'ship.page': { ask: { readonly on: On; readonly quality: number | null }; answer: ShipPage | null };
  /** Why the game wouldn't take a design name, in words that follow a colon; null for one it takes. */
  'ship.nameTrouble': { ask: { readonly name: string }; answer: string | null };
  /** A design name the game takes, made from a file's; '' when nothing of it is left. */
  'ship.nameFrom': { ask: { readonly name: string }; answer: string };
  'surface.finishValues': { ask: { readonly on: On; readonly faces: readonly UvSelection[] }; answer: FinishValues };
  'surface.cornerValues': { ask: { readonly on: On; readonly faces: readonly UvSelection[]; readonly what: 'glow' | 'intensity'; readonly at: readonly Vec3[] | null }; answer: Float32Array };
  'surface.paletteRows': { ask: { readonly on: On }; answer: readonly PaletteRow[] };
  'surface.paletteImage': { ask: { readonly on: On; readonly slot: number }; answer: Uint8Array | null };
  'surface.uvView': { ask: { readonly on: On; readonly faces: readonly UvSelection[]; readonly layer: UvLayer }; answer: readonly UvUnit[] };
  'surface.uvDisplay': { ask: { readonly on: On; readonly items: readonly UvDisplayItem[] }; answer: readonly (readonly UvDisplayUnit[])[] };
  'surface.figuresSign': { ask: { readonly on: On }; answer: string };
  'surface.drawnFaces': { ask: { readonly on: On; readonly part: number; readonly faces: readonly number[] }; answer: readonly (DrawnFace | null)[] };
  'surface.faceRead': { ask: { readonly on: On; readonly part: number; readonly state: number | null; readonly face: number }; answer: FaceFinish | null };
  'interior.snapPoints': { ask: { readonly on: On; readonly near: Box }; answer: SnapPoints };
  'interior.roomPlaced': { ask: { readonly on: On; readonly room: RoomRef }; answer: PlacedRoom };
  /** `start`: the state at the drag's start; `shown`: the trial made of it by the drag's own edit. */
  'interior.dragFigures': { ask: { readonly start: On; readonly shown: On; readonly rooms: readonly RoomRef[] }; answer: DragFigures };
  'interior.planFollow': { ask: { readonly on: On; readonly moves: readonly RoomMove[] }; answer: FollowPlan };
  'preview.enter': { ask: { readonly on: On; readonly choices: PreviewChoices; /** The quality the ship flies at, 1 to 255: of all its parts, fuel and rounds. Left out or null: the design's own minimum. */ readonly quality?: number | null; readonly eye: Vec3; readonly toward: Vec3; readonly lookedAt: Vec3 | null; /** Never outside the ship, wherever the eye is. */ readonly aboard: boolean }; answer: PreviewEntered };
  /**
   * Other volumes and another quality for the ship while it runs. `volumes`: all of the design's, as `allocations` gives them. `quality`: the one it flies at, 1 to 255, as in `preview.enter`; not the design's minimum quality. The frame is a step's without a tick.
   * Refused in words for the user, and then nothing changed, when the bays and FTL drives in `volumes` aren't those of the ship that runs. Ask `preview.tunes` first: of any other difference this can't know.
   */
  'preview.tune': { ask: { readonly run: number; readonly volumes: readonly Allocation[]; readonly quality: number }; answer: PreviewFrame };
  /** Whether `preview.tune` makes the ship that runs, begun with `was`, into `now`: the two differ in their volumes, and else in nothing it flies by (name, description, thumbnail, minimum quality and the stored hull volume may differ). It needs no run. */
  'preview.tunes': { ask: { readonly was: On; readonly now: On }; answer: boolean };
  /** One of `held`, `turn` and `look` a tick; `does` before the first. */
  'preview.step': { ask: { readonly run: number; readonly held: Uint32Array; readonly turn: Int32Array; readonly look: Int32Array; readonly does: readonly PreviewDoes[]; /** What one who sits does; left out for one who walks. */ readonly hands?: PreviewHands | null }; answer: PreviewFrame };
  'preview.choose': { ask: { readonly run: number; readonly choices: PreviewChoices; /** The setting was chosen: the ship goes to that start, even the one it has left. */ readonly again?: boolean }; answer: PreviewFrame };
  /** `eye` in the world's frame. `have`: the keys of the tiles the page still holds. `most`: how many new ones at most; the coarse ones and the nearest come first. */
  'preview.ground': { ask: { readonly run: number; readonly eye: Vec3; readonly have: Uint32Array; readonly most: number }; answer: PreviewGround };
  /** The same in the world made of `setting` and `lowest` (PreviewWorld.made), of a core without a run: the ground's own thread. */
  'preview.tiles': { ask: { readonly setting: PreviewSetting; readonly lowest: number; readonly eye: Vec3; readonly have: Uint32Array; readonly most: number }; answer: PreviewGround };
  /** `of`: the globe's place in `PreviewWorld.globes`. Null where there are no clouds. */
  'preview.weather': { ask: { readonly of: number }; answer: PreviewWeather | null };
  /** 96 x 96 x 96 of RGBA, and 64 x 64 of one byte. */
  'preview.cloudNoise': { ask: Readonly<Record<string, never>>; answer: { readonly cloud: Uint8Array; readonly blue: Uint8Array } };
  /** The map of a globe, by its place in `PreviewWorld.globes`: longitude over the width with 0 in the middle, north up; RGBA, top row first. Some tenths of a second, so a thread of its own asks. */
  'preview.globeMap': { ask: { readonly of: number }; answer: { readonly w: number; readonly h: number; readonly px: Uint8Array } };
  'preview.crew': { ask: { readonly run: number }; answer: { readonly now: number; readonly rows: readonly PreviewPerson[]; readonly undid: readonly PreviewUndid[]; readonly kept: readonly PreviewKept[] } };
  'preview.orders': { ask: { readonly run: number }; answer: PreviewOrders };
  'preview.order': { ask: { readonly run: number; readonly change: PreviewChange }; answer: PreviewOrders };
  /** `who`: places in `preview.crew`'s rows; the first of them answers, in a frame's `told`. */
  'preview.units': { ask: { readonly run: number; readonly who: readonly number[]; readonly order: PreviewUnitOrder }; answer: null };
  /** Another ship as the target. `refused`: words for the user, and nothing changed. Free `on` when it has answered. */
  'preview.target': { ask: { readonly run: number; readonly on: On; readonly name: string; readonly quality: number | null; readonly place: PreviewPlace; readonly behaves?: PreviewBehaves | null; /** The user's ship is made ready for the fight as well: charged, its crew at their stations. */ readonly ready?: boolean }; answer: { readonly refused: string | null; readonly frame: PreviewFrame } };
  'preview.changeTarget': { ask: { readonly run: number; readonly does: 'place' | 'mend' | 'remove'; readonly place: PreviewPlace | null }; answer: PreviewFrame };
  /** null leaves a thing as it is; `rounds`: gun, round, gun, round. */
  'preview.guns': { ask: { readonly run: number; readonly quality: number | null; readonly rounds: Uint32Array | null; readonly holdFire: boolean | null; readonly skillMs: number | null }; answer: { readonly quality: number; readonly holdFire: boolean; readonly skillMs: number; readonly guns: readonly PreviewGun[] } };
  'preview.fight': { ask: { readonly run: number }; answer: { readonly now: number; /** The last 40 of each ship. */ readonly shots: readonly PreviewShot[]; readonly tally: PreviewTally; readonly enemyTally: PreviewTally; /** Null for a target without a crew. */ readonly enemy: PreviewEnemyReport | null; readonly refused: readonly PreviewRefused[]; readonly held: readonly { readonly who: number; readonly why: PreviewWhy }[]; /** Every turret and bay; empty without a target. */ readonly bears: readonly PreviewBears[]; /** The user's and the target. */ readonly ships: readonly (PreviewShipHurt | null)[] } };
  /** `estimate` null without a target. `checked`: the date the formulas were compared with the game's code, or null. */
  'preview.estimate': { ask: PreviewEstimateSetup; answer: { readonly estimate: PreviewEstimate | null; readonly checked: string | null } };
  /** The names of the game's pictures the station panels paint with: a page gives them to the run's core by `files.file` ('pictures'), and the two fonts by `files.font`. */
  'preview.pictures': { ask: Readonly<Record<string, never>>; answer: readonly string[] };
  'figure.make': { ask: { readonly body: PreviewBody; readonly outfit: PreviewOutfit }; answer: { readonly skins: readonly FigureSkin[] } };
  /** API 1.3 multi-archetype builder: arbitrary `(speciesKey, body, outfitKind 0..=4)` with DNA4->Human fallback and 61 rest bones. */
  'figure.archetype': { ask: { readonly speciesKey: string | null; readonly body: PreviewBody; readonly outfitKind: PreviewOutfitKind }; answer: FigureArchetypeOut };
  /** A picture a FigureSkin names; null when its file can't be read. Asked where `figure.make` is. */
  'figure.picture': { ask: { readonly file: string }; answer: GamePicture | null };
  'preview.leave': { ask: { readonly run: number }; answer: null };
  /** The ship as the mods' displays are fed with it. The ship doesn't go on for it. */
  'preview.modShip': { ask: { readonly run: number }; answer: PreviewModShip };
  /** The triangles of its hull, nine numbers each (rust: mod_ship.rs mod_hull): asked for once a run. */
  'preview.modHull': { ask: { readonly run: number }; answer: Float32Array };
  /** API 1.3 static walk-geometry snapshot plus stock crew `serverActors`. */
  'preview.modWalk': { ask: { readonly run: number }; answer: PreviewModWalk };
  /** API 1.3 stock Preview crew snapshot (`run.own.crew.people`). */
  'preview.serverActors': { ask: { readonly run: number }; answer: readonly PreviewServerActor[] };
  /** The parts of a design with a tag in their group name, by part id. `kinds`: the displays that the mods here have; with none, every one is refused, and it still says whether there are any. It needs no run. */
  'displays.tagged': { ask: { readonly on: On; readonly kinds: readonly DisplayKind[] }; answer: readonly TaggedFace[] };
  /** All live parts whose group name contains a tag token matching `prefix` (empty matches `#osd`/`#osm`). */
  'preview.taggedParts': { ask: { readonly on: On; readonly prefix: string }; answer: readonly ModTaggedPartInfo[] };
  /** Lit textured geometry for a single Hull or generic `Part_Mesh` part; null for other part types. */
  'preview.partMesh': { ask: { readonly on: On; readonly partId: number }; answer: ModPartMesh | null };
  /** Reads a character file, and refuses in words what isn't one. It needs no run. */
  'preview.character': { ask: { readonly file: Uint8Array }; answer: PreviewCharacter };
  /** Plays a recorded walk (rust: preview/recording.rs) at once; a `saw` line every so many ticks. */
  'preview.play': { ask: { readonly run: number; readonly walk: string; readonly every: number }; answer: { readonly walk: string; readonly said: readonly PreviewSaid[]; readonly frame: PreviewFrame } };
  'tools.step': { ask: StepAsk; answer: StepOut };
  'tools.between': { ask: { readonly before: On; readonly after: On }; answer: Between };
  'tools.shape': { ask: { readonly on: On; readonly part: number }; answer: { readonly faces: number; readonly triangles: number; readonly box: { readonly min: Vec3; readonly max: Vec3 } | null } };
  'tools.symmetryPlane': { ask: { readonly on: On; readonly part: number; readonly axis: MirrorPlane['axis'] }; answer: { readonly plane: MirrorPlane; readonly mirrored: boolean } };
  'tools.facePoints': { ask: { readonly on: On; readonly part: number; readonly elements: unknown }; answer: readonly (readonly Vec3[])[] | null };
  'tools.sketches': { ask: { readonly on: On }; answer: readonly { readonly part: number; readonly path: string }[] };
  'tools.triangles': { ask: { readonly on: On }; answer: number };
  'tools.weight': { ask: { readonly on: On }; answer: number };
  /** The faults where parts meet. With `before`, those the change from it made. */
  'shapes.joins': { ask: { readonly on: On; readonly before: On | null; readonly only: readonly [number, number] | null }; answer: JoinsTold };
  'shapes.joinPlace': { ask: { readonly on: On; readonly a: number; readonly b: number; readonly near: Vec3 | null }; answer: JoinPlace };
  /** `parts` null: every Hull and Mesh part. */
  'shapes.section': { ask: { readonly on: On; readonly plane: PlaneAsk; readonly parts: readonly number[] | null }; answer: ShipSection };
  'shapes.sectionPicture': { ask: { readonly on: On; readonly plane: PlaneAsk; readonly parts: readonly number[] | null; readonly names: readonly { readonly part: number; readonly name: string }[]; readonly reference: LaidPicture | null; readonly size: number }; answer: { readonly png: Uint8Array; readonly section: ShipSection; /** Each part's color by name, in the section's order. */ readonly colors: readonly string[] } };
  /** One answer a point; with none, one, where the two are nearest. */
  'shapes.apart': { ask: { readonly on: On; readonly a: number; readonly b: number; readonly points: readonly Vec3[] }; answer: readonly Apart[] };
  /** `parts` null: the closed Hull parts, without overlays. */
  'shapes.volumes': { ask: { readonly on: On; readonly parts: readonly number[] | null }; answer: PartVolumes };
  /** A loft's profiles as a drawing, and a line for each section. `spec` as addSectionLoft takes it. */
  'shapes.profiles': { ask: { readonly spec: unknown; readonly size: number }; answer: { readonly png: Uint8Array; readonly lines: readonly string[] } };
  /** 2 to 4 pictures from left to right in one PNG. */
  'shapes.sideBySide': { ask: { readonly pictures: readonly { readonly png: Uint8Array; readonly title: string }[] }; answer: Uint8Array };
  /** `px`: where the place is, in the reference's own pixels. */
  'shapes.markPlace': { ask: { readonly picture: LaidPicture; readonly at: Vec3; readonly maxSide: number }; answer: { readonly png: Uint8Array; readonly px: readonly [number, number]; readonly onPicture: boolean } };
  /** The camera that sees the ship as a reference shows it, for render's `view`. */
  'shapes.camera': { ask: { readonly picture: LaidPicture }; answer: { readonly eye: Vec3; readonly target: Vec3; readonly up: Vec3; readonly orthoHeight: number } };
  'files.font': { ask: { readonly name: 'lcars' | 'sans' | 'pixel' | /** The station panels' own, rust: texture/font.rs PANEL_FONTS. */ 'panel' | 'panelBold'; readonly bytes: Uint8Array }; answer: null };
  'files.file': { ask: { readonly of: 'textures' | 'pictures' | 'icons' | 'models' | 'bodies'; readonly name: string; readonly bytes: Uint8Array | null }; answer: null };
  'files.source': { ask: { readonly root: string | null; readonly files: readonly { readonly path: string; readonly text: string }[] }; answer: null };
  'files.icon': { ask: { readonly commodity: number }; answer: string | null };
  /** A font file of the user's (api.fontFiles), once for each copy of the core. Refused when the bytes have another hash or are no font. */
  'files.ownFont': { ask: { readonly sha256: string; readonly bytes: Uint8Array }; answer: null };
  /** What the game draws of a ship and its designer doesn't (types/render/game.ts). */
  /** `commandScreens`: with the screen a command console has while it shows another station, for Preview; its large display has the picture COMMAND_PICTURE. */
  'game.models': { ask: { readonly on: On; readonly commandScreens?: boolean }; answer: GameModels };
  /** Every effect that shows in that state, whether or not a face has it. `step` and `rand`: the effect clock's frames, 0 to 5. */
  'game.effects': { ask: { readonly on: On; readonly state: ShipState; readonly damage: number | null; readonly step: number; readonly rand: number }; answer: readonly ShownEffect[] };
  /** Null for a design with nothing in it. */
  'game.shield': { ask: { readonly on: On; readonly seconds: number }; answer: ShieldBubble | null };
  /** The ribbons are turned to an eye looking along `toward`. Null where no engine shows anything. `contrail`: the empire's color, 0 to 255. */
  'game.streaks': { ask: { readonly on: On; readonly state: ShipState; readonly toward: Vec3; readonly contrail: Vec3 | null }; answer: EngineStreaks | null };
  'game.screens': { ask: { readonly alert: Alert | null; readonly damage: number; readonly seconds: number }; answer: GameScreens };
  /** The switches under 3 m from `at`. */
  'game.buttons': { ask: { readonly on: On; readonly at: Vec3 }; answer: readonly DoorButtons[] };
  /** A picture named in the answers above. */
  'game.picture': { ask: { readonly file: string }; answer: GamePicture | null };
  /** The ship as the game lights and draws it (types/render/look.ts). */
  'look.ship': { ask: { readonly on: On }; answer: ShipLook };
  /** Null for a part a ship doesn't show. */
  'look.part': { ask: { readonly on: On; readonly part: number }; answer: DrawArrays | null };
  'look.toPoint': { ask: { readonly on: On; readonly part: number }; answer: Int32Array | null };
  /** Null for a part with no picture of its own on a ship, and where its file can't be read. */
  'look.picture': { ask: { readonly on: On; readonly part: number }; answer: ShipPicture | null };
  /** The ship's lamps outside, by their switches. */
  'look.lamps': { ask: { readonly on: On }; answer: ShipLamps };
  'look.aboard': { ask: { readonly on: On; readonly eye: Vec3 }; answer: boolean };
  'read.state': { ask: { readonly on: On }; answer: StateOut };
  'read.head': { ask: { readonly design: Design }; answer: DesignHeadOut };
  /** `Design.headRest`: the header's bytes. */
  'read.headRest': { ask: { readonly design: Design }; answer: Uint8Array };
  /** The palette's image in that slot, as stored. */
  'read.image': { ask: { readonly design: Design; readonly slot: number }; answer: Uint8Array | null };
  'read.parts': { ask: { readonly design: Design }; answer: PartsOut };
  /** `index` is the part's place, not its id. */
  'read.part': { ask: { readonly design: Design; readonly index: number }; answer: Omit<Part, 'faces'> };
  'read.faces': { ask: { readonly design: Design; readonly index: number }; answer: readonly Face[] };
  'read.companion': { ask: { readonly companion: Companion; readonly have: readonly Companion[] }; answer: CompanionOut };
  /** The module's empty companion (rust: empty_companion), by its handle. */
  'read.empty': { ask: null; answer: Companion };
  /** Edits checked and not run, as `doc.edit` reads them (`one`: refused in the edit's own words, as commandOf does, and a design's edit only), and the step's label. */
  'read.command': { ask: { readonly edits: readonly Edit[]; readonly companion: CompanionEdit | null; readonly label: string | null; readonly one: boolean }; answer: { readonly label: string } };
  /** From true to false every reading of edits, but `read.command`'s, spends one Budget (withShapeBudget). */
  'read.budget': { ask: { readonly shared: boolean; /** Triangles that count as built already, for a test. */ readonly spent?: number }; answer: null };
  /** A drawer of a paint stack's tiles (rust: stack_tile_drawer), kept until `read.stackDrop`; `why` where it can't be drawn (stackDrawer's words). */
  'read.stack': { ask: { readonly design: Design; readonly companion: Companion; readonly texture: string; readonly laid: Readonly<Record<string, LaidLayer | GivenLaid>> | null; /** The layer files' pixels in place of the companion's. */ readonly pixels: Readonly<Record<string, number>> | null }; answer: StackOut };
  /** Pixels kept for `read.stack` to name by number, one that is in no companion of the module: a layer file's, or a laid-out mask's or gradient's. `back`: those no ask will name again. */
  'read.give': { ask: { readonly give: readonly (readonly [number, Raster | Uint8Array])[]; readonly back: readonly number[] }; answer: null };
  'read.stackTile': { ask: { readonly drawer: number; readonly tile: number }; answer: Uint8Array };
  /** One that isn't there is no fault. */
  'read.stackDrop': { ask: { readonly drawer: number }; answer: null };
  /** Runs the finalize pass up to where its first step starts (`start`), or its framework step (`search`), and keeps what it found with the design: false when the pass ends there, refused. */
  'read.finalize': { ask: { readonly design: Design; readonly until: 'start' | 'search' }; answer: boolean };
  /** generateTexture's checks of its arguments, and nothing drawn. */
  'read.textureOptions': { ask: { readonly kind: string; readonly opts: unknown }; answer: null };
  'handles.drop': { ask: { readonly handles: readonly Handled[] }; answer: null };
  'handles.count': { ask: null; answer: readonly [number, number, number, number] };
}
