// SPDX-License-Identifier: MIT
// A library texture as the document worker sends it to the page: core reads the bundled file and decodes it as the game
// loads that id (api.libraryTextureImage), so the view draws the same bytes core's renderer samples and the browser's
// color management never touches it. Types only: main, the worker and the page all import this file.

/**
 * The worker's answer to a 'libraryTexture' request: library id `id`'s pixels as the game loads them (`shownId` the id
 * whose image it is, an id past the end showing ConstructionZone), RGBA with the top row first, at mip level `level`
 * (0, or the level that fits the page's largest texture), and how it wraps up and down; 'missing' when the bundled file
 * can't be read or doesn't decode; 'stale' when the worker was lost before it answered (the page asks again).
 */
export type LibraryTextureAnswer =
  | { ok: true; id: number; shownId: number; w: number; h: number; px: Uint8Array; level: number; wrapV: 'repeat' | 'clamp' }
  | { ok: false; reason: 'missing' | 'stale' };

/**
 * The worker's answer to an 'ownTexture' request: part `part`'s own picture as core's 'edit' look samples it
 * (api.ownTextureImage), keyed as api.ownPicture keys it, RGBA with the top row first, with how it wraps and whether it
 * has mip levels. Failures: 'missing' (the picture can't be read, or the part has none now), 'stale' (the design moved on,
 * or the worker was lost: the page asks again), and for a Sketch part 'refused' (its file is outside what the window may
 * read), 'tooLarge' (over 64 MB), 'unreadable' (it isn't an image Drydock reads), with `file` the sketch's file as a note may show it
 * (shownFolder's ~ and a capped length, never a whole path).
 */
export type OwnTextureAnswer =
  | { ok: true; key: string; w: number; h: number; px: Uint8Array; wrapU: 'repeat' | 'clamp'; wrapV: 'repeat' | 'clamp'; mipmaps: boolean }
  | { ok: false; reason: 'missing' | 'stale' }
  | { ok: false; reason: SketchMissReason; key: string; file: string; sketch: true };

/** Why a Sketch's image isn't shown: outside what the window may read, not found, larger than 64 MB, or not an image Drydock reads. */
export type SketchMissReason = 'refused' | 'missing' | 'tooLarge' | 'unreadable';
