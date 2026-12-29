// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Drawings } from './drawings';
import type { Folding } from './folding';
import type { FitView } from '../fit/reference';
import type { Vec3 } from '../format/binary';
import type { DesignState } from '../geometry/state';
import type { DoorRecord } from './doors';
import type { HiddenFaces } from './hidden-faces';
import type { LinkGroup } from './links';
import type { NewPartType } from './new-part-type';
import type { PlacedProps } from './placed-props';
import type { PropLibrary } from './prop-library';
import type { RoomsEntry, RoomsUnused } from './rooms';
import type { Sketch } from './sketches';
import type { SurfaceEntry } from './surface';
import type { SystemsEntry } from './systems';

/** A saved probe's end: a part, or a point. */
export type ProbeEnd = {
    readonly part: number;
} | {
    readonly at: Vec3;
};

/** A probe kept by name: a walk from one end to the other with doors and gear as `state` has them. */
export interface SavedProbe {
    readonly name: string;
    readonly from: ProbeEnd;
    readonly to: ProbeEnd;
    readonly state: DesignState;
    /** Keys this version doesn't know, kept as read and written back (on the probe, its ends and its state). Never applied. */
    readonly extra?: ProbeExtra;
}

export interface ProbeExtra {
    readonly keys?: Readonly<Record<string, unknown>>;
    readonly from?: Readonly<Record<string, unknown>>;
    readonly to?: Readonly<Record<string, unknown>>;
    readonly state?: Readonly<Record<string, unknown>>;
}

/**
 * A picture placed round the design to model from. Its file is a path relative to the design's folder ('/' between
 * names, no '..', drive or leading '/'), so the design and its pictures can move together. Feet.
 */
export interface ReferencePlane {
    /** 'ref-1', 'ref-2', ...: unique in the file; a new plane takes one above the highest. */
    readonly id: string;
    readonly file: string;
    /**
     * The axis view it was put on ('front', 'back', 'left', 'right', 'top', 'bottom'), or null for a plane placed any other way. A
     * plane that names a view has that view's frame as its u and v (referenceFrame, within 1e-6); one turned off it is null.
     */
    readonly view: FitView | null;
    /** The picture's centre. */
    readonly origin: Vec3;
    /** Unit and square: the picture's right and up as seen from its front. */
    readonly u: Vec3;
    readonly v: Vec3;
    /** Above 0. heightFt is widthFt times the picture's height over its width, kept through every change of size. */
    readonly widthFt: number;
    readonly heightFt: number;
    /** 0 to 1. */
    readonly opacity: number;
    readonly locked: boolean;
    readonly shown: boolean;
    /** Keys this version doesn't know, kept as read and written back. Never applied. */
    readonly extra?: Readonly<Record<string, unknown>>;
}

/** A part kept symmetric while it is edited: the plane square to `axis` at `at` feet, the side `keep` kept. */
export interface LiveSymmetry {
    readonly axis: 'x' | 'y' | 'z';
    readonly at: number;
    readonly keep: 'positive' | 'negative';
}

/** Entries read from a file that this version couldn't use (wrong shape), as the file had them. Written back unchanged, never applied or stale-checked. */
export interface UnusedEntries {
    readonly names: Readonly<Record<string, unknown>>;
    readonly moves: Readonly<Record<string, unknown>>;
    readonly stationSets: Readonly<Record<string, unknown>>;
    readonly probes: readonly unknown[];
    readonly references: readonly unknown[];
    readonly symmetry: Readonly<Record<string, unknown>>;
    /** Left out when there is none (a file from before links were kept). */
    readonly links?: Readonly<Record<string, unknown>>;
    /** Left out when there is none (a file from before sketches were kept). */
    readonly sketches?: readonly unknown[];
    /** The part names (top-level `names`) that couldn't be used. Left out when there is none. */
    readonly partNames?: Readonly<Record<string, unknown>>;
    /** The hidden faces (top-level `hiddenFaces`) that couldn't be used. Left out when there is none. */
    readonly hiddenFaces?: Readonly<Record<string, unknown>>;
    /** The door records (top-level `doors`) that couldn't be used. Left out when there is none. */
    readonly doors?: Readonly<Record<string, unknown>>;
    /** The 3D cursor (top-level `cursor`) when it couldn't be used, as the file had it. Left out when there is none or it was read. */
    readonly cursor?: unknown;
    /** The library's props (top-level `library.props`) that couldn't be used, by key. Left out when there is none. */
    readonly library?: Readonly<Record<string, unknown>>;
    /** The keys of the top-level `library` this version doesn't know, as the file had them. Left out when there is none. */
    readonly libraryKeys?: Readonly<Record<string, unknown>>;
    /**
     * The top-level `library` when its id, next or props couldn't be used, as the file had it (the design then isn't a
     * library). Left out when there is none or it was read.
     */
    readonly libraryValue?: unknown;
    /** The library refs and placed props (top-level `props.libraries`, `props.placed`) the reader couldn't use, by key. Left out when there is none. */
    readonly props?: {
        readonly libraries?: Readonly<Record<string, unknown>>;
        readonly placed?: Readonly<Record<string, unknown>>;
    };
    /** The keys of the top-level `props` this version doesn't know, as the file had them. Left out when there is none. */
    readonly propsKeys?: Readonly<Record<string, unknown>>;
    /** The top-level `props` when its libraries or placed couldn't be used, as the file had it. Left out when there is none or it was read. */
    readonly propsValue?: unknown;
    /** The texture list's textures (top-level `surface.textures`) that couldn't be used, as the file had them. Left out when there is none. */
    readonly surface?: readonly unknown[];
    /** The keys of the top-level `surface` this version doesn't know, as the file had them. Left out when there is none. */
    readonly surfaceKeys?: Readonly<Record<string, unknown>>;
    /** The top-level `surface` when its textures, pins or repeat size couldn't be used, as the file had it. Left out when there is none or it was read. */
    readonly surfaceValue?: unknown;
    /** The top-level `systems` when its quality couldn't be used, as the file had it. Left out when there is none or it was read. */
    readonly systemsValue?: unknown;
    /** The top-level `newPartType` when it is neither 'Hull' nor 'Mesh', as the file had it. Left out when there is none or it was read. */
    readonly newPartTypeValue?: unknown;
    /** The rooms and links (top-level `rooms`) that couldn't be used, by key, as the file had them. Left out when there is none. */
    readonly rooms?: RoomsUnused;
    /** The top-level `rooms` when it couldn't be used whole (a newer version, or a header of the wrong shape), as the file had it. Left out when there is none or it was read. */
    readonly roomsValue?: unknown;
    /** The groups (top-level `groups`) that couldn't be used, by key, as the file had them. Left out when there is none. */
    readonly groups?: Readonly<Record<string, unknown>>;
    /** The top-level `groups` when it isn't an object, as the file had it. Left out when there is none or it was read. */
    readonly groupsValue?: unknown;
    /** The records of folding gear (top-level `folding.parts`) that couldn't be used, by key, as the file had them. Left out when there is none. */
    readonly folding?: Readonly<Record<string, unknown>>;
    /** The keys of the top-level `folding` this version doesn't know, as the file had them. Left out when there is none. */
    readonly foldingKeys?: Readonly<Record<string, unknown>>;
    /** The top-level `folding` when it couldn't be used whole (a newer version, or another shape), as the file had it. Left out when there is none or it was read. */
    readonly foldingValue?: unknown;
    /** The drawings (top-level `drawings.parts`) that couldn't be used, by key, as the file had them. Left out when there is none. */
    readonly drawings?: Readonly<Record<string, unknown>>;
    /** The keys of the top-level `drawings` this version doesn't know, as the file had them. Left out when there is none. */
    readonly drawingsKeys?: Readonly<Record<string, unknown>>;
    /** The top-level `drawings` when they couldn't be used whole (a newer version, or another shape), as the file had them. Left out when there is none or they were read. */
    readonly drawingsValue?: unknown;
    /** The guide's steps (top-level `guide`) that couldn't be used, by id, as the file had them. Left out when there is none. */
    readonly guide?: Readonly<Record<string, unknown>>;
    /** The top-level `guide` when it isn't an object, as the file had it. Left out when there is none or it was read. */
    readonly guideValue?: unknown;
    /** The ignored checks (top-level `ignored`) that couldn't be used, as the file had them. Left out when there is none. */
    readonly ignored?: readonly unknown[];
    /** The top-level `ignored` when it isn't a list, as the file had it. Left out when there is none or it was read. */
    readonly ignoredValue?: unknown;
    readonly systemMarkers?: Readonly<Record<string, unknown>>;
    readonly systemMarkersValue?: unknown;
    readonly modPacks?: readonly unknown[];
    readonly modPacksValue?: unknown;
}

/** Lightweight metadata reference to a mod or asset pack stored in companion JSON (no binary bytes). */
export interface ModPackRef {
    readonly id: string;
    readonly version: string;
    readonly sha256: string;
    readonly url?: string;
}

/** Something the user ignores: a check's findings of a kind, or the one place about these parts. It never holds for what stops the ship. */
export interface IgnoreMark {
    /** The finding's id. */
    readonly check: string;
    /** The parts of the place, each once in order, none for a finding about no part. Left out for the whole kind. */
    readonly parts?: readonly number[];
    /** How many findings a place's mark is for: with more of them there, they all show again. */
    readonly count: number;
    /** The worst it holds for: a worse finding shows. */
    readonly weight: 'breaks' | 'shows' | 'detail';
    /** Keys this version doesn't know, kept on write. */
    readonly extra?: Readonly<Record<string, unknown>>;
}

/** What the file has of one step of the building guide. */
export interface GuideMark {
    readonly done: boolean;
    /** Keys this version doesn't know, kept on write. */
    readonly extra?: Readonly<Record<string, unknown>>;
}

/** A group the user made: its name, its own parts by id, its rooms by key, and the key of the group it stands in, if any. A part is in one group at most. */
export interface PartGroup {
    readonly name: string;
    readonly parts: readonly number[];
    /** Left out for none. A room is in one group at most, and its parts aren't listed for it. */
    readonly rooms?: readonly string[];
    readonly within?: string;
    readonly extra?: Readonly<Record<string, unknown>>;
}

export interface Companion {
    readonly version: 1;
    /** By station id: part ids to add to the station's set, and to take out of it. */
    readonly stationSets: Readonly<Record<string, {
        readonly add: readonly number[];
        readonly remove: readonly number[];
        readonly extra?: Readonly<Record<string, unknown>>;
    }>>;
    readonly probes: readonly SavedProbe[];
    /** The reference pictures, in the order they were added. */
    readonly references: readonly ReferencePlane[];
    /** By part id: the parts kept symmetric while they are edited. */
    readonly symmetry: Readonly<Record<string, LiveSymmetry>>;
    /** By group key ('link-1', ...): parts that are linked copies sharing one surface, each with its placement (links.ts). */
    readonly links: Readonly<Record<string, LinkGroup>>;
    /** The sketches, in the order they were made: strokes over a reference picture (in its frame) or in the view (sketches.ts). */
    readonly sketches: readonly Sketch[];
    /** By part id: the part's display name (part-names.ts). The game's group field is never touched. */
    readonly names: Readonly<Record<string, string>>;
    /** By part id: the faces hidden in edit mode, each as its corner positions (hidden-faces.ts). The game has no flag for them. */
    readonly hiddenFaces: HiddenFaces;
    /** By door id: what the door builder made the door from (doors.ts). The game has no place for it. */
    readonly doors: Readonly<Record<string, DoorRecord>>;
    /**
     * The 3D cursor in feet (cursor.ts): left out at the origin and in a document's own companion, which keeps it beside
     * the companion, outside the undo history (DesignDocument.cursor). A save writes withCursor(companion, cursor).
     */
    readonly cursor?: Vec3;
    /** A prop library's props (prop-library.ts): left out in a design that isn't a library. */
    readonly library?: PropLibrary;
    /** The props this design places from prop libraries (placed-props.ts): left out when it places none. */
    readonly props?: PlacedProps;
    /** The Surface workspace's texture list (surface.ts): left out until an edit makes one; surfaceOf derives it from the .SoH then. */
    readonly surface?: SurfaceEntry;
    /**
     * The Systems workspace's entry (systems.ts): the chosen quality its numbers are worked out at. Left out until
     * setQuality makes one; qualityOf gives DEFAULT_QUALITY then.
     */
    readonly systems?: SystemsEntry;
    /**
     * The part type Shift+A last added a shape as (new-part-type.ts): left out until chosen. The edit that sets it rides
     * in the undo step of the first shape added with it.
     */
    readonly newPartType?: NewPartType;
    /**
     * The rooms record (rooms.ts): each room and link, and the parts Drydock made for them. Left out until
     * an edit makes one (Interior I1); a design opened writes nothing.
     */
    readonly rooms?: RoomsEntry;
    /**
     * The user's groups by key ('group-1', ...): parts picked together and named, which a click takes as one. Left out when
     * there are none.
     */
    readonly groups?: Readonly<Record<string, PartGroup>>;
    /** By landing gear's id: its pieces, how they move, and what is taken out (folding.ts). Left out when there is none. */
    readonly folding?: Readonly<Record<string, Folding>>;
    /** What parts were drawn with, and what the user set them to stand on (drawings.ts). For one part ask drawingOf, as linked copies share a drawing. Left out when there is none. */
    readonly drawings?: Drawings;
    /** By guide step's id: whether the user ticked it (setGuideStep). It goes with the ship. Left out when there is none. */
    readonly guide?: Readonly<Record<string, GuideMark>>;
    /** What the user ignores of the checks (setIgnored). problemCauses parts it from the rest; ask that, not this. Left out when there is none. */
    readonly ignored?: readonly IgnoreMark[];
    /** By part id: pure right-handed orthonormal local orientation matrix (zero translation). Left out when empty. */
    readonly frames?: Readonly<Record<string, readonly number[]>>;
    /** By the id of a fire control station or console whose firing point was picked on a part: that part, or null for one deleted since. Ask firingPoint, not this. Left out when empty. */
    readonly firingPoints?: Readonly<Record<string, number | null>>;
    /** Preview-only coordinates for unplaced systems, keyed by system name. Left out when empty. */
    readonly systemMarkers?: Readonly<Record<string, Vec3>>;
    /** Lightweight metadata references to signed mod/asset packs (no base64 bytes). Left out when empty. */
    readonly modPacks?: readonly ModPackRef[];
    /** Top-level keys this version doesn't know, kept on write. */
    readonly other: Readonly<Record<string, unknown>>;
    /** Left out when there is nothing: entries the file had that this version couldn't use, kept so a write loses nothing. */
    readonly unused?: UnusedEntries;
}

/** An entry whose parts the design no longer holds. */
export interface StaleEntry {
    readonly where: 'stationSets' | 'probes' | 'symmetry' | 'links' | 'sketches' | 'names' | 'hiddenFaces' | 'doors' | 'library' | 'props' | 'surface' | 'rooms' | 'groups' | 'folding' | 'drawings';
    /** The entry's key: a part id, a probe's name, a linked group's key, a sketch's id, a prop's key, or a placed prop's key. */
    readonly key: string;
    /** The part ids the design no longer holds; none for a sketch, which names a picture (its text says which). */
    readonly missing: readonly number[];
    readonly text: string;
}

/** What a recovery copy can leave out of its companion: a part kept as read because it couldn't be used, or layers past what a copy holds. */
export type RecoveryLeftOut = 'textures' | 'props' | 'library' | 'layers';

/** The edits a companion takes, each one undo step in the design's document (api: commandOfCompanionEdit). */
export type CompanionOp = 'setStationSet' | 'saveProbe' | 'deleteProbe' | 'dropStaleEntries' | 'setReference' | 'setReferences' | 'removeReference' | 'setLiveSymmetry' | 'unlinkPart' | 'setSketch' | 'setSketches' | 'removeSketch' | 'setPartName' | 'hideFaces' | 'showFaces' | 'makeProp' | 'updateProp' | 'dissolveProp' | 'makePropLocal' | 'relocateLibrary' | 'setQuality' | 'setNewPartType' | 'setGuideStep' | 'setIgnored' | 'setSystemMarkers' | 'setModPacks' | 'putBackNotes';

/** A station set's change: the part ids to add to the set and to take out of it. A list left out is empty. */
export interface StationSetChange {
    readonly add?: readonly number[];
    readonly remove?: readonly number[];
}
