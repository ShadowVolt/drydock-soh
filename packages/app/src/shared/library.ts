// SPDX-License-Identifier: MIT
// The library hook's exchange as main and the page both see it (Systems S1 Task 7, after the 12-07 library plan): the
// request ops, a result as read, the status shown, the outcome of an action and a list of the library. Types and
// constants only: the page imports this file, so nothing here pulls in Node or core.

/** The largest side of a library thumbnail, in px: the hook sends a picture at most this size, and the server drops a larger one. */
export const LIBRARY_THUMBNAIL_PX = 256;

/** The most bytes Drydock reads of one result file in the hook folder: 64 MB of JSON. */
export const MAX_RESULT_BYTES = 64 * 1024 * 1024;

/** The most bytes Drydock reads of one picture in the hook folder: 1 MB. */
export const MAX_PICTURE_BYTES = 1024 * 1024;

/** The requests the hook takes (its README, "Request and result files" and "Your library and storage media"). */
export type HookOp = 'status' | 'finalize' | 'library' | 'media-save' | 'library-export';

/** A result as read from `results/<id>.json`: an object whose `id` is the request's. The rest is the hook's, unchecked. */
export type HookResult = { id: string; ok: boolean; error?: string; expired?: boolean } & Record<string, unknown>;

/**
 * The game's state as the status bar shows it. `build` is the label the hook gives, or the client's md5 when the hook
 * doesn't know the build. `waiting` is the hook's reason other requests wait (a running job, a game dialog), or null.
 * `oldHook`: the reply had no `busy` field, so the hook is older than the one that answers status during a job.
 */
export type LibraryStatus =
  | { kind: 'unavailable'; text: string }
  | { kind: 'checking' }
  /** oldHook: an older hook gave no answer while a library action waits on it, which it never does during a job. */
  | { kind: 'notRunning'; oldHook?: true }
  | { kind: 'tooOld'; text: string }
  | { kind: 'refused'; build: string; text: string }
  | { kind: 'ready'; build: string; inGame: boolean; inStudio: boolean; busy: boolean; waiting: string | null; offline: boolean; oldHook: boolean };

/**
 * What a library action came to, in one sentence (`text`) and the lines that go under it (the game's report, the
 * thumbnail's origin). `needsFinalize`: a save found no current final copy, so nothing was sent and the page runs
 * Finalize first.
 */
export interface LibraryOutcome {
  kind: 'done' | 'notDone' | 'refused' | 'stopped' | 'needsFinalize';
  text: string;
  lines: string[];
}

/** One design of the library list, as plain text; the picture is a checked PNG or null. */
export interface LibraryDesign {
  id: number;
  name: string;
  state: string;
  architect: string;
  thumbnail: Uint8Array | null;
}

/**
 * The library list as the panel shows it. `text` is null for a whole list, and else the sentence to show (a list that
 * may be incomplete, an empty first answer, the hook's error). `nextIsRefresh`: the next press asks the server again
 * (`refresh: true`), as no list came and the hook won't ask by itself any more.
 */
export interface LibraryListView {
  designs: LibraryDesign[];
  text: string | null;
  nextIsRefresh: boolean;
}

/** The library save's options: where the game finalizes, and in designer mode whether the game takes its own picture. */
export interface LibrarySaveOptions {
  mode: 'anywhere' | 'designer';
  gamePicture: boolean;
}
