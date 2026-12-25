// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { ChangeEvent, CompanionEdit, Edit, LayerBytes, LayerTrouble, NoteWarning, Raster, Vec3 } from '../api';
import type { HeldPaint, HostEvent, LayerToSave, OutsideHow, OutsideResult, PortLike, SheetNotes } from './protocol';

export type Checks = HostEvent & {
    type: 'checks';
};

export type Timing = HostEvent & {
    type: 'timing';
};

export type Failed = HostEvent & {
    type: 'checksFailed';
};

/** The client; the curated api exports it as CheckClient. */
export declare class CheckClientBase {
    constructor(port: PortLike);
    /** The newest version a reply gave: 0 before a design is open. */
    get version(): number;
    /** True while the newest check result is for an older version than the design's (never before a design is open). */
    get updating(): boolean;
    /** The newest check result, or null before the first one lands. Must not be mutated. */
    get latest(): Checks | null;
    /**
     * Opens a design's bytes, with its companion file's text when there is one; the warnings are the companion's. The
     * text's unsaved images are read only with `trustUnsaved` (a recovery copy Drydock recorded, or the worker's own
     * text the page kept); otherwise they are left out with a warning. `held` is the paint the page kept for a worker it lost.
     */
    open(bytes: Uint8Array, companionText?: string | null, o?: {
        companionUnreadable?: boolean;
        trustUnsaved?: boolean;
        held?: HeldPaint;
    }): Promise<{
        version: number;
        warnings: string[];
        companionUnreadable: boolean;
        facesApart: { part: number; state: number | null; faces: number }[];
    }>;
    /**
     * Applies edits as one undo step named `label`. check: false is a drag step: no check runs until a step asks for one.
     * `notes` are core's notes on an edit that changed nothing (change null), and `noteWarnings` those of them that warn;
     * the change carries them otherwise. `companion` goes with the edits as the same undo step (a hand "Make symmetric
     * now": the part and its live symmetry together); a refusal of either refuses both. With no edits, the step is the
     * companion edit alone, with its notes, under `label`.
     */
    edit(label: string, edits: Edit[], o?: {
        check?: boolean;
        companion?: CompanionEdit;
    }): Promise<{
        version: number;
        change: ChangeEvent | null;
        notes: string[];
        noteWarnings: NoteWarning[];
    }>;
    /**
     * Makes the last step again with `edits` in its place, as one undo step named `label` (the adjust-last panel).
     * `version` is the version the reply to that step's own request gave: when another step has moved the history since,
     * the host refuses with AMEND_STALE and changes nothing. Other refusals are core's, as an edit's, and leave the step.
     * `companion` goes with the edits as an edit's does; with no edits, the step is that companion edit alone, under its
     * given label (Make Prop's panel renaming its prop).
     */
    amend(version: number, label: string, edits: Edit[], o?: {
        companion?: CompanionEdit;
    }): Promise<{
        version: number;
        change: ChangeEvent | null;
    }>;
    /** Applies a companion edit as one undo step: its version and what it changed (null when it changed nothing). */
    companionEdit(edit: CompanionEdit): Promise<{
        version: number;
        change: ChangeEvent | null;
    }>;
    /**
     * Renames reference pictures a save stored under new names (old relative path to new) in the companion and its whole
     * history, with no undo step: its version and what it changed (null when no picture had one of those names).
     */
    renameReferences(renamed: Record<string, string>): Promise<{
        version: number;
        change: ChangeEvent | null;
    }>;
    /**
     * Renames library refs a save to another folder rebased (old relative path to new) in the companion and its whole
     * history, with no undo step: its version and what it changed (null when no ref had one of those paths).
     */
    renameLibraryPaths(renamed: Record<string, string>): Promise<{
        version: number;
        change: ChangeEvent | null;
    }>;
    /**
     * Drops the texture list's unsaved images written into the textures folder for save `of` (its saveId, a save for the
     * disk) from the companion and its whole history, with no undo step: its version and what it changed (null when none was
     * held). `files`: each image's name to the file it is in, which the states take. Only the bytes that save gave are
     * dropped: another image made under the same name since stays unsaved.
     */
    dropSavedSources(of: number, files: Record<string, string>): Promise<{
        version: number;
        change: ChangeEvent | null;
    }>;
    /**
     * Gives the paint layers their pixels from the PNGs the textures folder holds (by the names the companion gives them),
     * with no undo step, in every state of the history that has none for them. Send them one at a time. `loaded`: those some state took. `trouble`: those of them the user should know of, and `older`: the
     * textures, whole now, whose sheet wasn't drawn from such a file; give both, gathered, to layerNotes.
     */
    loadLayers(files: Record<string, LayerBytes>, fonts?: { sha256: string; bytes: Uint8Array }[]): Promise<{
        version: number;
        change: ChangeEvent | null;
        trouble: LayerTrouble[];
        older: string[];
        loaded: string[];
    }>;
    /** Draws every sheet that is out of date with its layers again, with no undo step, and gives what that has to say. A save for the disk does it too. `only`: the ids of the textures to draw. */
    commitSheets(only?: readonly string[]): Promise<{
        version: number;
        change: ChangeEvent | null;
        sheets: SheetNotes;
    }>;
    /**
     * Records what was written for save `of` (its saveId): each layer file's name now and the hash of its bytes, in every
     * state of the history, with no undo step. `moved`: the design is in another folder, so no other file is known there.
     * `sources`: the hash the companion written has for each source file.
     */
    savedLayers(of: number, files: Record<string, {
        file: string;
        sha256: string;
    }>, moved?: boolean, sources?: Record<string, string>): Promise<{
        version: number;
        change: ChangeEvent | null;
    }>;
    /**
     * Takes in a file another program changed (HostRequest 'takeOutside'): what became of it for each layer or texture that
     * has it. Loads of the same file within half a minute, with nothing between them, are one undo step.
     */
    takeOutside(o: {
        file: string;
        png: Uint8Array;
        how: OutsideHow;
        label: string;
        into?: {
            texture: string;
            layer: string;
            mask?: boolean;
        };
        check?: 'load' | 'tell' | 'doubt';
        only?: string;
        sources?: Record<string, Uint8Array>;
    }): Promise<{
        version: number;
        change: ChangeEvent | null;
        outside: OutsideResult[];
    }>;
    /** Takes the last change back: its version and what it changed; null when there is nothing to undo. */
    undo(o?: {
        forget?: boolean;
    }): Promise<{
        version: number;
        change: ChangeEvent;
    } | null>;
    /** Makes the last undone change again: its version and what it changed; null when there is nothing to redo. */
    redo(): Promise<{
        version: number;
        change: ChangeEvent;
    } | null>;
    /**
     * A change the client made no request for (one a caller in the host's own thread made, then told the host of with
     * noteChange) moved the design to version `v`. Raises `version` when `v` is newer and updates `updating` as a reply
     * does; that change asked for a check, so a drag held before it no longer holds checksFor back. An older `v` changes
     * nothing.
     */
    noteVersion(v: number): void;
    /**
     * The design's file bytes and its companion file's text. `companionText` is null when the companion file was read as
     * unreadable at open (`companionUnreadable` is true, and `warnings` says so), or when the design was opened with no
     * companion and it is still empty (no empty file need appear). `companionTextOverExisting` is companionText, or the
     * empty companion's text when that is null; the app needs it only in the null case. The caller owns the paths and
     * decides by where they lead (resolved, links followed, names compared as the platform does: ignoring case on
     * Windows), so it follows this rule for the companion path beside the save's path:
     * - the same file the design's companion was read from (or last written to), and `companionUnreadable` is true: write
     *   nothing there, even if the user has fixed the file since; tell the user it was left as it was;
     * - any other file already there, readable or not: write `companionTextOverExisting` over it, unless it is a link
     *   (never write through one), and tell the user in plain words that the old companion file was replaced, since left
     *   alone it would be applied to this design, by part id, at the next open;
     * - otherwise: write companionText when it isn't null, and nothing when it is.
     * `libraryRefs` lists the library refs' paths in the companion now and in every undo and redo state (none for an
     * unreadable companion): a save to another folder rebases them all. `unsaved` holds the texture list's images not in
     * the textures folder yet (file to base64 PNG, Surface B): write them there before the companion, then dropSavedSources.
     * `sourceNames` lists the source files the companion now and every undo and redo state name: a save to another folder copies them.
     * `forDisk`: a save to a file. The sheets are committed first (`sheets` is what that has to say), and `layers` lists the
     * loaded paint layers, with a PNG for each the disk doesn't hold and each `include` names; write those before the
     * design, then say so with savedLayers(saveId, …). `whole` gives every layer's pixels, for a page that lost its place.
     */
    save(o?: {
        forDisk?: boolean;
        include?: readonly string[];
        whole?: boolean;
    }): Promise<{
        saveId: number;
        layers: LayerToSave[];
        layerNames: string[];
        sheets: SheetNotes | null;
        pixels: Record<string, Raster> | null;
        bytes: Uint8Array;
        companionText: string | null;
        companionUnreadable: boolean;
        companionTextOverExisting: string;
        warnings: string[];
        libraryRefs: string[];
        sourceNames: string[];
        unsaved: Record<string, string>;
    }>;
    /**
     * Puts the 3D cursor at `at` (feet): no undo step, no version, no check; the next save writes it into the companion
     * text. `moved` is false when it was there already. Rejects for a point that isn't three finite numbers.
     */
    setCursor(at: Vec3): Promise<{
        moved: boolean;
    }>;
    /** Turns shape notes on or off for the checks from now on; the design is checked again when the flag changes. */
    setShapeNotes(on: boolean): Promise<{
        version: number;
    }>;
    /**
     * The first check result for `version` or a later one: what a Claude call waits on to report its own edit's delta.
     * When a later change overtook that version's check, the result is the later one's. Rejects at once when that
     * version's check (or a later one's) already failed and no result for it came, when the newest change was a drag step
     * that asked for no check (so none is coming; ask again after the drag's last step), and when the host is gone.
     */
    checksFor(version: number): Promise<Checks>;
    onChecks(fn: (e: Checks) => void): () => void;
    /** Called with the new value each time `updating` flips. */
    onUpdating(fn: (updating: boolean) => void): () => void;
    /** Called when a check threw: the version it was for and the message. The design is as it was; the next change is checked again. */
    onChecksFailed(fn: (e: Failed) => void): () => void;
    onTiming(fn: (e: Timing) => void): () => void;
}
