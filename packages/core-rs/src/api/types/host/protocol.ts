// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { ChangeEvent, CheckDelta, CheckResult, CompanionEdit, DesignPatch, Edit, LayerBytes, LayerTrouble, NoteWarning, Raster, Vec3 } from '../api';
import type { Suggestion } from '../format/errors';

/** The paint a client gives back with a design it opens again (a lost worker's): the layers' pixels and the unsaved images, by file, and the layer files whose pixels are still those on disk. */
export interface HeldPaint {
    pixels: Record<string, Raster>;
    images: Record<string, string>;
    onDisk: string[];
}

/** A paint layer's file in a save: the hash recorded for it (null for one never saved), and its PNG when the file on disk doesn't hold its pixels or was asked for by name. */
export interface LayerToSave {
    file: string;
    sha256: string | null;
    png?: Uint8Array;
}

/**
 * How a file another program changed is taken in: 'auto' only where nothing of the user's is in the way; 'use' and
 * 'resample' once the user said so, the latter for a picture of another size than its layer.
 */
export type OutsideHow = 'auto' | 'use' | 'resample';

/**
 * What became of such a file for one layer, or with `layer` null for one texture that shows it as its source: 'loaded' as a
 * step (`commit`: the texture's sheet showed its layers until then, so it is out of date by this alone); 'same', no new
 * pixels; 'conflict', for the user to answer: the layer was changed here too, or `because` there are steps to redo, an
 * earlier load of the file was undone, the layer is kept in another file now, or which part of the file a piece shows isn't known; 'differs', a source
 * file that holds another picture than the texture shows, when only that was asked (`check: 'tell'` or 'doubt'); 'unsure', one that may (`check: 'doubt'`); 'size', a layer's picture of another
 * size; 'unreadable', with the `reason` as the end of a sentence about the file; 'unloaded', a layer whose file wasn't
 * read yet (loadLayers does it).
 */
export interface OutsideResult {
    texture: string;
    layer: string | null;
    done: 'loaded' | 'same' | 'conflict' | 'differs' | 'unsure' | 'size' | 'unreadable' | 'unloaded';
    because?: 'redo' | 'undone' | 'moved' | 'part' | 'ship';
    size?: readonly [number, number];
    /** With 'size': the layer was changed here too, so resampling the file replaces that. */
    mine?: true;
    reason?: string;
    commit?: true;
}

/** What a client asks the host. Every request carries an id, and the host answers each with one 'reply' of that id. */
export type HostRequest = {
    id: number;
} & ({
    type: 'open';
    bytes: Uint8Array;
    companionText?: string | null;
    /** The companion file couldn't be read, whatever the text says: it is never written over. The reply says it too, for a text that can't be used as well. */
    companionUnreadable?: boolean;
    trustUnsaved?: boolean;
    held?: HeldPaint;
} | {
    type: 'edit';
    label: string;
    edits: Edit[];
    check?: boolean;
    companion?: CompanionEdit;
    /** The version of the design the edit's face numbers were picked on: refused when another has changed a named part since. */
    seen?: number;
} | {
    type: 'companionEdit';
    edit: CompanionEdit;
    seen?: number;
} | {
    type: 'renameReferences';
    renamed: Record<string, string>;
} | {
    type: 'renameLibraryPaths';
    renamed: Record<string, string>;
} | {
    type: 'dropSavedSources';
    of: number;
    files: Record<string, string>;
} | {
    type: 'undo';
    forget?: boolean;
    /** With forget: the version of the step to take back; refused (AMEND_STALE) when another step came after it. */
    version?: number;
} | {
    type: 'redo';
} | {
    type: 'loadLayers';
    files: Record<string, LayerBytes>;
    /** Font files for this copy of the core, by the SHA-256 of their bytes. */
    fonts?: { sha256: string; bytes: Uint8Array }[];
} | {
    type: 'commitSheets';
    only?: string[];
} | {
    type: 'takeOutside';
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
} | {
    type: 'save';
    forDisk?: boolean;
    include?: string[];
    whole?: boolean;
} | {
    type: 'savedLayers';
    of: number;
    files: Record<string, {
        file: string;
        sha256: string;
    }>;
    moved?: boolean;
    sources?: Record<string, string>;
} | {
    type: 'setShapeNotes';
    on: boolean;
} | {
    type: 'setCursor';
    at: Vec3;
} | {
    type: 'amend';
    version: number;
    label: string;
    edits: Edit[];
    companion?: CompanionEdit;
});

/**
 * What the host posts. A 'reply' answers one request. 'checks' is a check's result for the design at `version`, with
 * the delta against the result posted before it (against no problems for the first one after an open) and the time the
 * check took; 'timing' follows it with the same time, the design's part count and the number of problems, for the log.
 * An edit's reply that changed nothing (change null, no step) carries core's `notes` about it, when it made any, and
 * `noteWarnings`, the notes among them that warn (NoteWarning). A setCursor's reply carries `moved`: whether the cursor
 * moved (false when it was there already); its version is the version before it, since a cursor move counts none.
 * 'checksFailed' says the check for `version` threw: the design is untouched, no result was posted, and the next change
 * is checked as usual. A save's reply carries `unsaved` too: the texture list's images not yet in the textures folder
 * (file to base64 PNG), which the app writes there before the companion and then drops (dropSavedSources), and
 * `sourceNames`: every source file any state of the history names, which a save to another folder copies. It carries `bytes`, `companionText`, `companionUnreadable` and
 * `companionTextOverExisting`, each written with the 3D cursor (withCursor). `companionText` is left out when the companion file was read as unreadable at open
 * (`companionUnreadable` is then true and the reply's `warnings` say so), and is null when the design was opened with no
 * companion text and the companion is still empty, so no empty file needs writing. `companionTextOverExisting` is
 * companionText, or the empty companion's text when companionText is null or left out. The app owns the paths and
 * decides by where they lead (resolved, links followed, names compared as the platform does): when the save's companion
 * path is the file the design's companion was read from (or last written to) and `companionUnreadable` is true, it writes
 * nothing there, whatever that file holds now; when it is any other file that is already there, readable or not and not
 * a link, it writes `companionTextOverExisting` over it and tells the user the old companion file was replaced, since
 * left alone it would be applied to this design, by part id, at the next open; otherwise it writes companionText when
 * that isn't null, and nothing when it is. A save `forDisk` also carries `layers` (every paint layer file whose pixels are
 * loaded), `layerNames` (every layer file any state of the history names, which no other layer may be given) and `sheets`
 * (what the commit before it had to say); the app writes the layers first, then the design and the companion, then says
 * what it wrote with savedLayers.
 */
export type HostEvent = {
    type: 'reply';
    id: number;
    ok: true;
    version: number;
    change: ChangeEvent | null;
    notes?: string[];
    noteWarnings?: NoteWarning[];
    bytes?: Uint8Array;
    companionText?: string | null;
    companionUnreadable?: boolean;
    companionTextOverExisting?: string;
    warnings?: string[];
    /** Of an open: the joined faces that came apart (ops.ts FacesApart). */
    facesApart?: { part: number; state: number | null; faces: number }[];
    moved?: boolean;
    libraryRefs?: string[];
    sourceNames?: string[];
    unsaved?: Record<string, string>;
    layers?: LayerToSave[];
    layerNames?: string[];
    sheets?: SheetNotes;
    pixels?: Record<string, Raster>;
    trouble?: LayerTrouble[];
    older?: string[];
    loaded?: string[];
    outside?: OutsideResult[];
} | {
    type: 'reply';
    id: number;
    ok: false;
    error: string;
    suggest?: Suggestion;
    /** Refused for want of palette slots: how many are missing (SohError.noRoom). */
    noRoom?: number;
} | {
    type: 'checks';
    version: number;
    result: CheckResult;
    delta: CheckDelta;
    ms: number;
} | {
    type: 'checksFailed';
    version: number;
    error: string;
} | {
    type: 'timing';
    version: number;
    ms: number;
    parts: number;
    problems: number;
    shapeNotes: boolean;
};

/** What a commit has to say (api.committedSheets): `notes` on the sheets just drawn, and the textures whose last sheet stays. */
export interface SheetNotes {
    notes: string[];
    uncommitted: {
        texture: string;
        name: string;
        why: string;
    }[];
}

/** The client's end of the channel to its host: a worker's port, or anything with these two calls. */
export interface PortLike {
    postMessage(m: unknown): void;
    /** Calls `fn` with each message from the host; returns the call that stops it. */
    listen(fn: (m: unknown) => void): () => void;
    /**
     * Calls `fn` once with a plain-words reason when the host is gone (its port closed, its thread exited or crashed);
     * returns the call that stops it. A port that can't tell leaves this out, and a call to a host that is gone then waits.
     */
    onClose?(fn: (reason: string) => void): () => void;
}

/**
 * What a check server is sent, in order: a 'load' is the design from now on (an open, or a copy to mend after a
 * 'mirrorLost'); a 'patch' is one step from the design before it (diffDesign); a 'check' checks the design as the loads
 * and patches before it left it, with the shape-notes flag, and is answered with one 'checked' of its id.
 */
export type CheckJob = {
    type: 'load';
    bytes: Uint8Array;
} | {
    type: 'patch';
    patch: DesignPatch;
} | {
    type: 'check';
    id: number;
    version: number;
    shapeNotes: boolean;
    exactCompressed?: boolean;
};

/**
 * What a check server answers. 'checked' answers one 'check': its result and the time it took, or the error when it
 * threw or there was no design to check. 'mirrorLost' says a patch didn't fit the server's copy: send a 'load'; until
 * then every check is answered ok: false.
 */
export type CheckAnswer = {
    type: 'checked';
    id: number;
    version: number;
    ok: true;
    result: CheckResult;
    ms: number;
} | {
    type: 'checked';
    id: number;
    version: number;
    ok: false;
    error: string;
} | {
    type: 'mirrorLost';
    error: string;
};
