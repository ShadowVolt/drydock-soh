// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Companion } from '../companion/index';
import type { Raster } from '../companion/surface-paint';
import type { Vec3 } from '../format/binary';
import type { Design } from '../format/design';
import type { Part } from '../format/parts';
import type { HullMotion } from './hull-motion';

/**
 * A note that warns of something the user may want to act on (points merged when they landed on others, quads split
 * into triangles), with a short form for a status bar. `note` is one of the change's notes, word for word; a note with
 * no warning is routine (the count of points moved, say).
 */
export interface NoteWarning {
    note: string;
    short: string;
    /** The parts it is about, for a Show beside it; left out where it names none that are there. */
    parts?: number[];
}

export type ChangeEvent = {
    kind: 'design';
    /**
     * The parts the change added, removed and changed, when the command knows them: all three or none. The core's own
     * commands give them (empty for a rename or a palette slot); a host's own command may leave them out, and then
     * which parts changed is unknown.
     */
    added?: number[];
    removed?: number[];
    changed?: number[];
    /** As a parts change's notes. */
    notes?: string[];
    /** As a parts change's warnings. */
    warnings?: NoteWarning[];
    /** As a parts change's told. */
    told?: string[];
    /** Set when the companion changed in the same step: which of its parts changed. See ChangeEvent 'companion'. */
    companion?: CompanionKey[];
    /** As a parts change's overlays. */
    overlays?: OverlayFollow;
    /** As a parts change's across. */
    across?: number[];
} | {
    kind: 'parts';
    added: number[];
    removed: number[];
    changed: number[];
    /** Set when the design's properties (bay or FTL lists) changed as well. */
    props?: true;
    /** What the edit wants the builder to know, when it has something (applyLook's 'animated sign', say). */
    notes?: string[];
    /** The notes that warn, each with its short form (NoteWarning); left out when none does. */
    warnings?: NoteWarning[];
    /** What Claude is told of the edit beside the notes (how deep a cut went, say). The app shows none of it. */
    told?: string[];
    /** Set when the companion changed in the same step (a command with a `companion` step): which of its parts changed. */
    companion?: CompanionKey[];
    /**
     * Set when overlay parts followed the hull the edit moved (build/hull/overlay-follow.ts): `followed`, parts not
     * marked as overlays that moved with it; `unattached`, parts with corners over hull that is gone, left where they were.
     */
    overlays?: OverlayFollow;
    /**
     * Parts it made for the other side of the ship, as what they are the counterpart of stands on a form that is on both. They are among `added`
     * too, or, of a step that was adjusted, among `changed`: whoever picks what a step made leaves them out.
     */
    across?: number[];
} | {
    /** The companion changed and the design did not: which of its parts changed, in this order. */
    kind: 'companion';
    keys: CompanionKey[];
    /** No part changed: never set, so a reader of a design change's ids finds none here. */
    added?: never;
    removed?: never;
    changed?: never;
    /** What the edit wants the builder to know, when it has something (Make Prop's helpers, Update Prop's parts joining and leaving). */
    notes?: string[];
    warnings?: never;
    companion?: never;
    across?: never;
};

/** What the overlay follow did in a change: the parts not marked as overlays that followed, and those left over gone hull. */
export interface OverlayFollow {
    followed: number[];
    unattached: number[];
}

/** The parts of a companion an edit can change. */
export type CompanionKey = 'stationSets' | 'probes' | 'references' | 'symmetry' | 'links' | 'sketches' | 'names' | 'hiddenFaces' | 'doors' | 'library' | 'props' | 'surface' | 'systems' | 'newPartType' | 'rooms' | 'groups' | 'folding' | 'drawings' | 'guide' | 'ignored' | 'firingPoints' | 'systemMarkers' | 'modPacks';

export interface Command {
    readonly label: string;
    /**
     * Pure: must not mutate `d` or `c`. Throws SohError on refusal. `c` is the companion before the command, for a command
     * whose design edit reads it (a door rebuild reads the door's record, build/door-builder.ts); DesignDocument gives it,
     * and a host that leaves it out runs the command as on a design with no companion.
     */
    run(d: Design, c?: Companion): {
        design: Design;
        change: ChangeEvent;
    };
    /**
     * The companion after the command, given the companion before it (less the live symmetry of the parts `run`
     * removed; see DesignDocument.apply) and the design `run` gave. Pure: must not mutate
     * `c`, and returns `c` itself when it changes nothing (a part it leaves as it was stays the same object). Throws
     * SohError on refusal. Left out, the command leaves the companion as it was. Called once, after `run` on the same
     * instance (DesignDocument.apply; commandOfEdits calls each edit's in turn after every run), so a command may hand
     * on what its last run found, such as the id of a part it added (duplicateLinked, arrayPart linked). `before` is the
     * companion from before the edit, the removed parts' links and live symmetry still in it, for a command that must
     * see them (joinParts refuses a linked copy among the parts it joins away); it is only read. DesignDocument always
     * gives it; a caller that leaves it out means the companion `c` is. Inside commandOfEdits, `before` is the companion
     * before the whole list, while `c` carries what the earlier edits' steps made.
     */
    companion?(c: Companion, d: Design, before?: Companion): Companion;
    /**
     * The ids of parts this command removes (or removes and adds again under the same id) whose place in a placed prop
     * its own `companion` step accounts for: a prop update dropping a member the library dropped, or putting one back.
     * Before that step, the parts a change removes leave their placed props, and each one's stable id is recorded in
     * the placed prop's `removed` as the user's deletion; the parts named here leave with nothing recorded. Called once,
     * after `run` on the same instance, as `companion` is. Left out, every removed part counts as the user's deletion.
     */
    ownRemovals?(): readonly number[];
    /**
     * How the last run moved the points of the parts it changed, when the command knows it better than a comparison of
     * the parts before and after can (moveElements' moved points, push-pull's moved region): read once, after `run`, by
     * the overlay follow (build/hull/overlay-follow.ts). Left out, the follow works it out from the edit's kind.
     */
    motions?(): readonly HullMotion[];
}

/**
 * A paint layer's file as the design and the disk have it: the hash of the file as last read or written (null for one never
 * saved), whether its pixels are loaded, and whether a save has to write them: they have changed since, or they came from
 * a file that isn't the one the design had on record.
 */
export interface LayerState {
    file: string;
    sha256: string | null;
    loaded: boolean;
    changed: boolean;
}

export interface DesignDocumentOptions {
    /**
     * Receives an error thrown by a change listener. Without it the error is
     * rethrown from a microtask, which in Node is an uncaught exception that
     * ends the process; a long-running host (the MCP server) should pass one.
     */
    onListenerError?: (err: unknown) => void;
    /** The design's companion (station-set overrides, saved probes, reference pictures, live symmetry); EMPTY_COMPANION when left out. */
    companion?: Companion;
    /** The most bytes of paint pixels the history keeps; MAX_HISTORY_PIXELS when left out. The last step is always kept. */
    maxHistoryPixels?: number;
}

export declare class DesignDocument {
    constructor(design: Design, options?: DesignDocumentOptions);
    static load(blob: Uint8Array, options?: DesignDocumentOptions): DesignDocument;
    get design(): Design;
    /** The design's companion as the last edit, undo or redo left it. */
    get companion(): Companion;
    /** The 3D cursor in feet: the companion's at construction, then where setCursor put it. Undo and redo leave it. */
    get cursor(): Vec3;
    /**
     * Puts the 3D cursor at `at` (feet): no undo step, no change to the history, no change event. True when it moved.
     * Throws SohError for a point that isn't three finite numbers. A save writes withCursor(companion, cursor).
     */
    setCursor(at: readonly [number, number, number]): boolean;
    /** The part the game holds under `id` (the last of that id in the file; see partsById), or undefined. */
    part(id: number): Part | undefined;
    save(fileVersion?: 1 | 2): Uint8Array;
    /**
     * Runs the command's `run`, then its `companion` on the design `run` gave. A throw from either leaves everything
     * untouched. When neither the design nor the companion changed it is a no-op: no history, redo kept, no event. A
     * design or parts change that came with a companion change names its keys in `companion`. A companion change's keys are the parts of the companion that changed, whatever the command said.
     * A change that removes parts also drops their live symmetry and takes them out of their linked groups, before the
     * command's own `companion` runs, so one undo brings back the parts and their entries together.
     */
    apply(cmd: Command): ChangeEvent;
    /**
     * Replaces the last undo step with `cmd` run on the state before that step, as one move (the adjust-last panel): the
     * new step, labeled `cmd.label`, takes the old one's place, so one undo goes back before both. Emits one change event
     * from the state shown now to the new one: the parts added, removed and changed between them, and the companion keys
     * that differ. Refused with a SohError, changing nothing, when there is no step, when a redo is waiting, and when
     * `cmd` changes nothing (the step would be taken away with none in its place); a refusal of `cmd` itself leaves the
     * old step in place. Null, with the label replaced and no event, when the new state is the shown one's very objects.
     * The 3D cursor is outside the history and stays where it is.
     */
    amendLast(cmd: Command): ChangeEvent | null;
    /**
     * Runs `cmd` on the state shown and puts what it made in that state's place: no undo step, and redo kept (a save
     * commits the paint layers this way, Surface C). The step that led here ends in the new state and the one redo brings
     * back starts from it, so undo returns the state before the last step, and redo this one. Emits `cmd`'s change and
     * returns it; null, with no event, when `cmd` changed nothing. A refusal leaves everything as it was.
     */
    settle(cmd: Command): ChangeEvent | null;
    /**
     * Every state the history holds, oldest first: the one before the oldest step, then the one each step left, with its
     * label; `at` is the state shown now. For a host that keeps something of its own beside each.
     */
    historyStates(): {
        states: {
            design: Design;
            companion: Companion;
            label: string | null;
        }[];
        at: number;
    };
    /**
     * Renames reference pictures (`renamed`: old relative path to new) in the companion now and in every state undo and
     * redo reach, as a save that stored them under new names does: no undo step, the history kept. Each state is renamed
     * by renameReferenceFilesIn, so one state reached twice stays one object. Emits a 'companion' change for the
     * references when the companion now changed, and returns it; null when it didn't.
     */
    renameReferenceFiles(renamed: Readonly<Record<string, string>>): ChangeEvent | null;
    /**
     * Takes the images a save wrote into the textures folder out of the texture list's unsaved ones (companion
     * surface.unsaved), now and in every state undo and redo reach (Surface B): no undo step, the history kept, so an undo
     * past the save never brings back an image already on disk. `saved`: by the name each had, the file it is in now, whose
     * name the state takes, and the bytes written (base64). A state that holds other bytes under that name (an undo and a
     * new image during the save) keeps them unsaved, name and all. One state reached twice stays one object. Emits
     * a 'companion' change for the texture list when the companion now changed, and returns it; null when it didn't.
     */
    dropSavedSources(saved: Readonly<Record<string, {
        readonly file: string;
        readonly png: string;
    }>>): ChangeEvent | null;
    /**
     * Gives the paint layers' pixels `p`, by layer file, to every state undo and redo reach, as a host that read the
     * files does (Surface C): no undo step, the history kept. A state takes a file only when one of its stacks names it
     * and it has no pixels for it yet. `hashes`: the hash of each file as read. Only a file that is the one the
     * design recorded counts as holding its layer; another's pixels show all the same, the record stays as it was, and the
     * next save writes them somewhere (layerStates' `changed`): reading a file never makes it the design's own. Emits a
     * 'companion' change when the state shown changed, and returns it; else null.
     */
    loadPixels(p: Readonly<Record<string, Raster>>, hashes?: Readonly<Record<string, string>>): ChangeEvent | null;
    /**
     * Records what a save wrote for the paint layers: by the name each had, its file now and the hash of the bytes on
     * disk there. Every state undo and redo reach takes the name and the hash, which say what the file holds and not what
     * the state's own pixels are, so the next save knows the file as its own. No undo step. Emits as loadPixels does.
     * `o.wrote`: the pixels each file was given, by the name it had, when they may not be the ones shown now (an edit
     * during the save); a file it leaves out counts as holding none of the design's. `o.moved`: the design is in another folder now, so no other file is known there.
     * `o.sources`: the hash of each source file as the save left it on record (SurfaceTexture.sourceHash).
     */
    savedPixels(files: Readonly<Record<string, {
        readonly file: string;
        readonly sha256: string;
    }>>, o?: {
        wrote?: ReadonlyMap<string, Raster>;
        moved?: boolean;
        sources?: Readonly<Record<string, string>>;
    }): ChangeEvent | null;
    /** A host gave the layer of `file` the pixels another program wrote there (a step of its own, which records their hash, `sha256`): the file holds them. */
    tookFile(file: string, raster: Raster, sha256: string): void;
    /** Whether a file of hash `sha256` was read as `raster`, or written from it, since the design was opened. */
    isFile(raster: Raster, sha256: string): boolean;
    /** The pixels layer file `file` held when it was last read or written, or null when that isn't known. */
    filePixels(file: string): Raster | null;
    /** Layer file `file` as it was read, where that isn't the one the design has on record (loadPixels), until a save or a step records it; else null. */
    fileOffRecord(file: string): {
        readonly sha256: string;
        readonly raster: Raster;
    } | null;
    /** The paint layers' files the design names now (of the stacks this version can use), each with how the disk has it. */
    layerStates(): LayerState[];
    /** The layer files read that aren't the ones the design has on record (loadPixels), until a save writes their layers. */
    layersOffRecord(): ReadonlySet<string>;
    /** The layer files named now or in any state undo and redo reach, each once: names a save may not give another layer. */
    layerFilesInHistory(): string[];
    /**
     * The files the texture list's sources name now or in any state undo and redo reach, each once: what a save to another
     * folder takes along, so an undo past it finds them. An image a state still holds itself (unsaved) is no file of that state.
     */
    sourceFilesInHistory(): string[];
    /**
     * Renames library refs (`renamed`: old relative path to new) in the companion now and in every state undo and redo
     * reach, as Save As into another folder rebases them: no undo step, the history kept. Each state is renamed by
     * renameLibraryPathsIn, so one state reached twice stays one object. Refused with a SohError, changing nothing, when
     * a new path isn't one a ref can hold (libraryPathProblem) or would lead two refs in any state to one file. Emits a 'companion' change for the props when the
     * companion now changed, and returns it; null when it didn't.
     */
    renameLibraryPaths(renamed: Readonly<Record<string, string>>): ChangeEvent | null;
    /**
     * The library refs' paths the companion holds now or in any state undo and redo reach (refs kept unread too), each
     * once: what a save to another folder has to rebase, so a redo never brings back a ref measured from the old folder.
     */
    libraryPathsInHistory(): string[];
    /**
     * Takes the last step back as if it had never been made (a slider drag put back with Esc): no redo entry is left, and
     * the redo that step cleared when it was made is back, so Redo reads as it did before the step. The state and the
     * companion are those before the step, the same objects. Emits the step's inverse change and returns it; null when
     * there is no step. Refused with a SohError, changing nothing, when the last step was undone (a redo is waiting).
     */
    takeBack(): ChangeEvent | null;
    undo(): ChangeEvent | null;
    redo(): ChangeEvent | null;
    get canUndo(): boolean;
    get canRedo(): boolean;
    get undoLabel(): string | null;
    get redoLabel(): string | null;
    onChange(fn: (e: ChangeEvent) => void): () => void;
}
