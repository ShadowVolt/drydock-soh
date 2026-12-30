// SPDX-License-Identifier: MIT
// The messages between the page and whatever runs the ship in Preview (src/worker/preview-runner.ts): a worker of the
// page's own today, or the page itself. They go over one port, in order, and say the same either way. The core's own
// records (ops.ts, Preview) cross as they are. Types and constants only.
//
// The page sets the pace. It sends one 'step' for a picture and no other before the answer; the runner has the clock,
// works out how many ticks have come due since the step before, and answers one 'frame'. So nothing piles up when either
// side is slow, a hidden page (which draws nothing) stands the ship still, and no timer runs anywhere.
//
// **Matrices cross as the core has them (rust: model/mat4.rs): row by row, the place at [3], [7] and [11].** three.js keeps
// them column by column. One function turns them, `threeOf` in renderer/preview/between.ts, and nothing else may.
import type { Allocation } from '@drydock-soh/core/api';
import type { Ops, PreviewBehaves, PreviewChange, PreviewChoices, PreviewPlace, PreviewOrders, PreviewUnitOrder, PreviewDoes, PreviewEntered, PreviewFrame, PreviewGround, PreviewHands, PreviewKept, PreviewModShip, PreviewModWalk, PreviewPerson, PreviewUndid } from '@drydock-soh/core-rs';
import type * as api from '@drydock-soh/core/api';
import type { Mat4 } from '@drydock-soh/core/api';
import type { ShipPicture } from './ship-picture';

/** A tick of the running ship, in ms (rust: preview/run.rs, The clock). */
export const PREVIEW_TICK_MS = 10;
/** A tick of the crew, in ms (rust: given.rs CREW_TICK_MS). */
export const PREVIEW_CREW_TICK_MS = 33;
/** The most ticks one step catches up; what is over is dropped, so a stop of the page is a stop of the ship and no leap. */
export const PREVIEW_CATCH_UP = 5;

/** Where the user looks from as they enter, in feet in the ship's frame (rust: run.rs Entry). */
export interface PreviewEntry {
  readonly eye: api.Vec3;
  /** The way they look: a direction, not a place. */
  readonly toward: api.Vec3;
  /** What the middle of the view meets; null when it meets nothing. */
  readonly lookedAt: api.Vec3 | null;
  /** They start over: aboard, wherever the eye is. Else an eye outside the ship begins outside. */
  readonly aboard: boolean;
}

/** What the user did since the step before. */
export interface PreviewWish {
  /** PREVIEW_HELD's bits: the keys down now, and those that went down and up again since. */
  readonly held: number;
  /**
   * All of the mouse's way since then, in the game's unit, 1/300 of a degree: right and up are positive, 0 is no new turn. In the core
   * one takes the place of what is left of the last, as in the game; a tick takes 10.8 degrees of it, and 10.8 more at the start of the next.
   */
  readonly turn: number;
  readonly look: number;
  readonly does: readonly PreviewDoes[];
  /** What they do at the station they sit at; null or left out for one who walks. */
  readonly hands?: PreviewHands | null;
}

/** The guns' choices and rows, the fight's list and the estimate, as the core answers them (ops.ts). */
export type PreviewGuns = Ops['preview.guns']['answer'];
export type PreviewFightList = Ops['preview.fight']['answer'];
export type PreviewEstimateAnswer = Ops['preview.estimate']['answer'];

/** From the page. 'enter' comes once and first; 'step' and 'choose' after its 'entered'. */
export type PreviewAsk =
  | { readonly type: 'enter'; /** The design's file (DocEvent 'previewLoaded'). */ readonly bytes: Uint8Array; /** What Drydock keeps beside it, as text: which parts join its rooms. */ readonly companion: string; readonly choices: PreviewChoices; readonly entry: PreviewEntry; /** Of all the ship's parts, 1 to 255 (api.qualityOf); left out, the design's own minimum. */ readonly quality?: number }
  | { readonly type: 'step'; readonly wish: PreviewWish }
  /**
   * Another setting, the power or the view, with the ship left as it is. Answered by a 'frame' of its own, which is no step's. `again`: the user chose the setting, so the ship goes to that start even if it is the one it
   * has flown from.
   */
  | { readonly type: 'choose'; readonly choices: PreviewChoices; readonly again?: boolean }
  /** The ground to draw for an eye (`preview.ground`), answered by a 'ground' with the same `ask`, a number of the page's own. The ship doesn't go on for it. One asked in a world the ship has left since is answered from the new one. */
  | { readonly type: 'ground'; readonly ask: number; readonly eye: api.Vec3; readonly have: Uint32Array; readonly most: number }
  /**
   * Other volumes, or another quality of the parts, under the ship as it runs: all of the volumes, as they are now. Answered by a 'frame', or by 'notTuned', and then the ship is as it was. It can take some tenths of
   * a second, for which the ship stands still.
   */
  | { readonly type: 'tune'; readonly volumes: readonly Allocation[]; readonly quality: number }
  /** The ship stands still from here to the next step, however long that is: the clock starts afresh there. Not answered. */
  | { readonly type: 'pause' }
  /**
   * What the station panels are painted with, before the user first sits: the worker's core reads no files. The page has them of the document worker, the names from
   * `preview.pictures`. Not answered; a panel painted before lacks its pictures.
   */
  | { readonly type: 'files'; readonly pictures: readonly { readonly name: string; readonly bytes: Uint8Array }[]; readonly fonts: { readonly panel: Uint8Array; readonly panelBold: Uint8Array } }
  /** The crew list, answered by a 'crew'. The ship doesn't go on for it. */
  | { readonly type: 'crew' }
  /** The ship's mission, or a change of it: both answered by an 'orders'. The ship doesn't go on for either. */
  | { readonly type: 'orders' }
  | { readonly type: 'order'; readonly change: PreviewChange }
  /** An order to some of the crew. Not answered but by what they say, in a frame's `told`. */
  | { readonly type: 'units'; readonly who: readonly number[]; readonly order: PreviewUnitOrder }
  /**
   * Another ship's design file as the target, read only; `quality` of all its parts, null for its own. `behaves`: what it does, left out for standing still. `ready`: the user's ship is made ready to fight as well. It takes seconds, and the ship stands still meanwhile. Answered by a 'frame' and a 'targeted'.
   */
  | { readonly type: 'target'; readonly bytes: Uint8Array; readonly name: string; readonly quality: number | null; readonly place: PreviewPlace; readonly behaves?: PreviewBehaves; readonly ready?: true }
  /** The target there is: moved, made whole with the user's ship, or taken away. Answered by a 'frame'. */
  | { readonly type: 'changeTarget'; readonly does: 'place' | 'mend' | 'remove'; readonly place: PreviewPlace | null }
  /** The guns' rounds and the crew at them; null leaves a thing as it is; `rounds` is one gun and its round. Answered by a 'guns'. */
  | { readonly type: 'guns'; readonly quality: number | null; readonly rounds: readonly [number, number] | null; readonly holdFire: boolean | null; readonly skillMs: number | null }
  /** The list of the fight, answered by a 'fight'. */
  | { readonly type: 'fight' }
  /** The estimate at this distance, with rounds of this quality (by bay), answered by an 'estimate'. The ship doesn't go on for it. */
  | { readonly type: 'estimate'; readonly quality: number; readonly rounds: Readonly<Record<number, number>>; readonly rangeM: number; readonly speedMs: number }
  /** The ship as mods see it, for their displays, answered by a 'modShip'. The ship doesn't go on for it. Asked ten times a second at the most, and never without a tagged face. */
  | { readonly type: 'modShip' }
  /** The triangles of its hull, for mods with `shape` in their uses, answered by a 'modHull'. Asked once a run. */
  | { readonly type: 'modHull' }
  /** API 1.3 static ship walk-geometry snapshot plus stock crew, answered by 'modWalk'. Asked once a run. */
  | { readonly type: 'modWalk' }
  /** The end of the run. Not answered. A worker is ended without it. */
  | { readonly type: 'leave' };

/** How a turret of a target with a crew stands now, as `turretPose` has it. The page hasn't its design. */
export interface PreviewPose {
  readonly part: number;
  readonly starts: readonly number[];
  readonly matrices: readonly Mat4[];
}

/** What names a part of the target: the page has the target's design nowhere else. `name`: its display name in the notes inside its file, null without one. */
export interface PreviewTargetPart {
  readonly id: number;
  /** Its type's name ('Hull', 'Door'). */
  readonly typeName: string;
  /** '' for none. */
  readonly group: string;
  readonly name: string | null;
}

/** To the page. After 'refused' or 'lost' the run is over and nothing more comes. */
export type PreviewSays =
  | { readonly type: 'entered'; readonly entered: PreviewEntered }
  | {
      readonly type: 'frame';
      /** The 'step' it answers, or a 'choose', a change of the target, or a 'tune'. */
      readonly to: 'step' | 'choose' | 'fight' | 'tune';
      readonly frame: PreviewFrame;
      /** How far the clock stood past the last tick, in ms, 0 to 10: the time the ship had when it was asked is `frame.now + over`. */
      readonly over: number;
      /** The pictures have come too slowly for a while, so that ticks are dropped in most steps and the walk is slower than in the game. */
      readonly slow: boolean;
      /** The target is another one from this frame on. */
      readonly another?: true;
      /** The turrets of the enemy that turned in this frame. */
      readonly poses?: readonly PreviewPose[];
    }
  | { readonly type: 'crew'; readonly now: number; readonly rows: readonly PreviewPerson[]; readonly undid: readonly PreviewUndid[]; readonly kept: readonly PreviewKept[] }
  | { readonly type: 'orders'; readonly orders: PreviewOrders }
  | { readonly type: 'ground'; readonly ask: number; readonly ground: PreviewGround }
  /** The answer to a 'target'. `refused`: words for the user, and the target there was stays. `picture`: how the new one is drawn; null when refused, or when it couldn't be made. */
  | { readonly type: 'targeted'; readonly refused: string | null; readonly picture: ShipPicture | null; /** The new one's parts; left out when refused. */ readonly parts?: readonly PreviewTargetPart[] }
  | { readonly type: 'guns'; readonly guns: PreviewGuns }
  | { readonly type: 'fight'; readonly fight: PreviewFightList }
  /** `rangeM`: the distance it was asked for. */
  | { readonly type: 'estimate'; readonly estimate: PreviewEstimateAnswer['estimate']; readonly checked: string | null; readonly rangeM: number }
  /** The answer to a 'modShip'. */
  | { readonly type: 'modShip'; readonly ship: PreviewModShip }
  /** `preview.modHull`'s. */
  | { readonly type: 'modHull'; readonly xyz: Float32Array }
  /** `preview.modWalk`'s. */
  | { readonly type: 'modWalk'; readonly walk: PreviewModWalk }
  /** The running ship can't take these volumes: a new start can. In the core's words, for the log. */
  | { readonly type: 'notTuned'; readonly text: string }
  /** The core said no. `fault`: not in words for the user, but a mistake of Drydock's, for the log. */
  | { readonly type: 'refused'; readonly text: string; readonly fault: boolean }
  /** The core failed. The design isn't touched: this was a copy, in a memory of its own. */
  | { readonly type: 'lost'; readonly reason: string };

/** What the worker is sent before all else: the core as the page compiled it. The page as its own runner needs none. */
export interface PreviewStart {
  readonly type: 'core';
  readonly core: WebAssembly.Module;
}
