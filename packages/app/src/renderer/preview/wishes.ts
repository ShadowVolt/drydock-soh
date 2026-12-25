// SPDX-License-Identifier: MIT
// Keys and mouse as the core's wish (PreviewWish), one for a picture. No key name goes past this file.
//
// The right answer: the game's two sets of keys, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:101-330 (Classic) and
// :367-412 (Modern), and its mouse, whose unit is 1/300 of a degree.
import { PREVIEW_HELD, type PreviewDoes, type PreviewPrompt } from '@drydock-soh/core-rs';
import { digitOf, type ActionId, type KeySet } from '../../shared/keys';
import type { PreviewWish } from '../../shared/preview-protocol';

/** What an action holds while its key is down, in both sets. */
const HELD: Readonly<Partial<Record<ActionId, number>>> = Object.freeze({
  'preview.forward': PREVIEW_HELD.forward,
  'preview.back': PREVIEW_HELD.back,
  'preview.left': PREVIEW_HELD.left,
  'preview.right': PREVIEW_HELD.right,
  'preview.up': PREVIEW_HELD.up,
  'preview.down': PREVIEW_HELD.down,
  'preview.run': PREVIEW_HELD.run,
  'preview.level': PREVIEW_HELD.level,
});

/**
 * And in each. Classic's Space is one control of the game's, a jump or the brake as the core finds. Modern's Space and C hold two each, and its X holds
 * the brake beside its press. Crouched lasts as long as the key is down.
 */
export const HELD_BY: Readonly<Record<KeySet, Readonly<Partial<Record<ActionId, number>>>>> = Object.freeze({
  classic: Object.freeze({ ...HELD, 'preview.jump': PREVIEW_HELD.brakeOrJump, 'preview.crouch': PREVIEW_HELD.crouch }),
  modern: Object.freeze({
    ...HELD,
    'preview.jump': PREVIEW_HELD.up | PREVIEW_HELD.jump,
    'preview.crouch': PREVIEW_HELD.down | PREVIEW_HELD.crouch,
    'preview.sit': PREVIEW_HELD.brake,
  }),
});
/** Any of these makes a held Shift the run's, and no key's modifier. */
const RUNS_WITH = PREVIEW_HELD.forward | PREVIEW_HELD.left | PREVIEW_HELD.right;

/** What an action does once, as its key goes down. E is sent plain: the core takes the door looked at, a station or the ladder, in the game's order. O's door, the lock and a lift's stop go by the prompt shown (`Wishes.down`). */
export const DOES_BY = Object.freeze({
  'preview.sit': { kind: 'sit' },
  'preview.prone': { kind: 'prone' },
  'preview.keepGoing': { kind: 'keep' },
  'preview.use': { kind: 'use' },
  'preview.light': { kind: 'light' },
  'preview.gear': { kind: 'gear' },
  'preview.brighter': { kind: 'lights', brighter: true },
  'preview.darker': { kind: 'lights', brighter: false },
} as const);

/**
 * How far a pixel of the mouse turns, in 1/300 of a degree: the game's MouseLookSensitivity / 1920 degrees, 256 unless the player sets another
 * (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:5898-5903, OpenShoresMain@063e763 src/lib/client/core/auclientglobal.cpp:355). Up and down alike, not inverted (:350).
 */
export const TURN_PER_PX = (256 / 1920) * 300;

/**
 * Whether a Shift that is held to run still counts for `code`. It is left out for the game's controls, so that S goes back and O works a door, but not
 * for the function keys, Enter, Esc and Backspace: Shift+F5 starts over while one runs after the ship.
 */
export const shiftStays = (code: string): boolean => /^(F\d{1,2}|Enter|NumpadEnter|Escape|Backspace)$/.test(code);

/** The place in the lift's list that a digit's key chooses: 1 is the first and 0 the tenth; null for another key. */
export function stopOf(code: string): number | null {
  const n = digitOf(code);
  return n === null ? null : (n + 9) % 10;
}

export class Wishes {
  /** The keys down now, and what each holds. */
  private readonly keys = new Map<string, number>();
  /** What was held at any time since the last `take`. */
  private since = 0;
  private does: PreviewDoes[] = [];
  /** The mouse's way since then, with what was less than one unit before. */
  private yaw = 0;
  private pitch = 0;

  constructor(private set: KeySet) {}

  /** The other set from here on, with every key let go. */
  use(set: KeySet): void {
    this.set = set;
    this.clear();
  }

  /**
   * Key `code` went down as `action` (never a repeat). O and Shift+O mean the door of `prompts`, a digit the stop at that place of the lift's list;
   * with none in reach they do nothing. The key counts as held until `up` hears its code, whatever modifiers are down then.
   */
  down(code: string, action: ActionId, prompts: readonly PreviewPrompt[]): void {
    const held = HELD_BY[this.set][action];
    if (held !== undefined) {
      this.keys.set(code, held);
      this.since |= held;
    }
    const does = doesOf(code, action, prompts);
    if (does) this.does.push(does);
  }

  up(code: string): void {
    this.keys.delete(code);
  }

  /**
   * Whether Shift is down for running, on the way forward or to a side: then the game doesn't read it as a key's modifier, so that S goes back and O
   * works a door (FilterModState, OpenShoresMain@063e763 src/lib/atom/controls/dicontrolinput.cpp:987-1060).
   */
  get shiftRuns(): boolean {
    let now = 0;
    let shift = false;
    for (const [code, held] of this.keys) {
      now |= held;
      shift ||= (held & PREVIEW_HELD.run) !== 0 && code.startsWith('Shift');
    }
    return shift && (now & RUNS_WITH) !== 0;
  }

  /** The mouse moved, in its own steps where the pointer is held raw (preview-mode.ts `takePointer`), else in CSS pixels: right turns right, up looks up. */
  look(dx: number, dy: number): void {
    if (!Number.isFinite(dx) || !Number.isFinite(dy)) return;
    this.yaw += dx * TURN_PER_PX;
    this.pitch -= dy * TURN_PER_PX;
  }

  /** Raises the head by so much (lowers it for less than 0), in radians: what brings it level again. */
  tilt(by: number): void {
    if (Number.isFinite(by)) this.pitch += by * (180 / Math.PI) * 300;
  }

  /**
   * What has come since the last call, for one step: a key down and up again meanwhile counts as held once. All of the mouse's way since
   * then goes in this one wish, and in no second: in the core a new turn takes the place of what is left of the last (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:6779-6825).
   */
  take(): PreviewWish {
    let now = 0;
    for (const held of this.keys.values()) now |= held;
    // `| 0`: a whole number for the core, and no -0.
    const wish: PreviewWish = { held: now | this.since, turn: Math.round(this.yaw) | 0, look: Math.round(this.pitch) | 0, does: this.does };
    this.yaw -= wish.turn;
    this.pitch -= wish.look;
    this.since = 0;
    this.does = [];
    return wish;
  }

  /** Lets every key go and forgets the rest: the window left, a pause. */
  clear(): void {
    this.keys.clear();
    this.rest();
  }

  /** Forgets what was pressed and the mouse's way; a key that is still down goes on. */
  rest(): void {
    this.since = 0;
    this.does = [];
    this.yaw = 0;
    this.pitch = 0;
  }
}

/** What a press does once, or null when it only holds or has nothing in reach. */
function doesOf(code: string, action: ActionId, prompts: readonly PreviewPrompt[]): PreviewDoes | null {
  if (action === 'preview.door' || action === 'preview.lock') {
    const door = prompts.find((p) => p.kind === 'door'); // the first is nearest the middle of the view
    return door ? { kind: action === 'preview.door' ? 'door' : 'lock', part: door.part } : null;
  }
  if (action === 'preview.stop') {
    const lift = prompts.find((p) => p.kind === 'lift');
    const at = stopOf(code);
    const stop = at === null ? undefined : lift?.stops[at];
    return lift && stop !== undefined ? { kind: 'lift', part: lift.part, stop } : null;
  }
  return (DOES_BY as Readonly<Partial<Record<ActionId, PreviewDoes>>>)[action] ?? null;
}
