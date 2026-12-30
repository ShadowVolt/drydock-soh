// SPDX-License-Identifier: MIT
// What a mod may do at the most. The hook in the game has the same numbers (hook/src/modlimits.h of the mods' repository), so that a mod meets the same limits in both. What is over is left out, with one line in the log.

/** Open at once in one ship, the nearest to the viewer first (rust: display_tags.rs MOST_DISPLAYS). */
export const MOST_DISPLAYS = 32;
/** Of one panel. */
export const MOST_STEPS = 4_000;
/** Of one scene, over all its lines, points and meshes; a text or a panel counts for one. */
export const MOST_POINTS = 20_000;
/** Of one scene's triangles. */
export const MOST_INDICES = 120_000;
/** A side of a finished picture. */
export const MOST_PIXELS = 2_048;
/** Of one text or log line; the rest is cut. */
export const MOST_TEXT_BYTES = 1_024;
export const MOST_CONTACTS = 256;
/** A panel's long side, in pixels. */
export const PANEL_LONG_SIDE = 1_024;
/** Between two feeds of the ship, in ms. */
export const FEED_MS = 100;
/** Draws of a display in a second: from the start, and the most (osm_pace). */
export const PACE = 10;
export const MOST_PACE = 60;
/** Of a ship's hull (rust: mod_ship.rs mod_hull). */
export const MOST_TRIANGLES = 2_000_000;

// Preview's own.

/** A mod's memory, in bytes: a module that asks for more isn't started, and one that grows past it fails. */
export const MOST_MEMORY = 256 * 1024 * 1024;
/** A mod that hasn't answered a 'draw' for so long is ended, in ms. */
export const ANSWER_MS = 2_000;
/** The same for its 'start', whose answer waits for the worker itself too, and that is read in while the ship is made ready. */
export const START_MS = 10_000;
/** Lines of a mod's log that go to the page with one answer; the rest is left out. */
export const MOST_LOG_LINES = 50;

// OSM API 1.3 limits (actors, rigs, assets, PNG decode, audio, storage, WASM scratch).
export const MAX_STORE_KEY_BYTES = 524_288;
export const MAX_STORE_TOTAL_BYTES = 8_388_608;
export const MAX_STORE_KEYS = 1_024;
export const MAX_ARCHETYPE_VRAM_BYTES = 100_663_296;
export const MAX_NPC_AUDIO_VOICES = 16;
export const MAX_SERVER_ACTOR_OOF_FT = 25;
export const MAX_OSMM_JOINTS = 64;
export const MAX_OSMM_RIG_TRIS = 50_000;
export const MAX_PACK_TRIANGLES = 200_000;
export const MAX_ASSET_FILE_BYTES = 4_194_304;
export const MAX_ASSET_PACK_BYTES = 33_554_432;
export const MAX_PACK_FILES = 512;
export const MAX_PNG_DIM = 2_048;
export const MAX_PNG_RGBA_BYTES = 16_777_216;
export const MAX_SCRATCH_BYTES = 4_096;
