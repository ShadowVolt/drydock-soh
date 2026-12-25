// SPDX-License-Identifier: MIT
// The messages between the page and the ground's own thread (src/worker/ground-worker.ts). It has a core of its own and no run: a tile of the game's land takes some 6 ms to make, eight a picture, and in the ship's thread five ticks would wait.
// Types only.
import type { Ops, PreviewGround } from '@drydock-soh/core-rs';

/** The first message is the core, as in Preview's own (preview-protocol.ts PreviewStart). `ask`: a number of the page's own. */
export type GroundAsk = { readonly type: 'core'; readonly core: WebAssembly.Module } | ({ readonly type: 'tiles'; readonly ask: number } & Ops['preview.tiles']['ask']);
/** After 'lost' nothing more comes. */
export type GroundSays = { readonly type: 'tiles'; readonly ask: number; readonly ground: PreviewGround } | { readonly type: 'lost'; readonly reason: string };
