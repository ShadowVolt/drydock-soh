// SPDX-License-Identifier: MIT
// Help with bug reports and the first run: what the reader window (the diagnostics before they are copied, and the
// getting-started guide), the worker's numbers about the open design and the first run's welcome share between their
// processes. Types and names only.
import type { Units } from './ipc';
import type { KeySet } from './keys';

/** The open design as numbers, for Help › Copy Diagnostics. */
export interface DesignShape {
  parts: number;
  /** How many parts of each type, by the game's name for the type (a fixed list; never a part's own name). */
  byType: Record<string, number>;
  triangles: number;
  /** Length, width and height of the box round the hull parts and round everything, in feet; null when there is none. */
  hullFt: [number, number, number] | null;
  modelFt: [number, number, number] | null;
  /** The size of the design as a file, in bytes. */
  fileBytes: number;
  /** The names in the design. They never go into the text: they are what is taken out of the error messages. */
  names: string[];
}

/** What the reader window shows. */
export interface ReaderDoc {
  title: string;
  /** A line over the text, or empty. */
  note: string;
  text: string;
  /** The text is Markdown, shown with its headings and lists; otherwise it is shown as it is. */
  markdown: boolean;
  /** Whether a Copy button shows. It copies exactly `text`. */
  copy: boolean;
  /**
   * The guide's pages, by their paths from the top of dist/about, and the one to start on. With them the window has a
   * list, a search and a way back, and `text` isn't shown.
   */
  pages?: ReaderPage[];
  at?: string;
}

export interface ReaderPage {
  path: string;
  text: string;
}

/** The guide's front page, which its list is made from. */
export const GUIDE_FRONT = 'guide/README.md';
export const GETTING_STARTED = 'getting-started.md';

export interface ReaderBridge {
  doc(): Promise<ReaderDoc>;
  /** Main puts the shown text on the clipboard. */
  copy(): void;
  /** Main opens this web address in the browser, where the shown text links to it. */
  open(url: string): void;
  close(): void;
  /** Main makes the window's text a step larger or smaller, or as it was. */
  zoom(step: ZoomStep): void;
}

export type ZoomStep = -1 | 0 | 1;

/** The sizes a reader window's text steps through, in percent. */
export const READER_ZOOMS: readonly number[] = Object.freeze([50, 67, 75, 90, 100, 110, 125, 150, 175, 200, 250, 300]);

/** The size a step from `percent`, staying within the ends. */
export function zoomed(percent: number, step: ZoomStep): number {
  if (step === 0) return 100;
  const next = step > 0 ? READER_ZOOMS.find((z) => z > percent) : [...READER_ZOOMS].reverse().find((z) => z < percent);
  return next ?? percent;
}

/** What a key or a turn of the wheel asks of the text's size; null when it isn't one of those. */
export function zoomStep(e: { ctrlKey: boolean; metaKey: boolean; altKey: boolean; key?: string; deltaY?: number }): ZoomStep | null {
  if (!(e.ctrlKey || e.metaKey) || e.altKey) return null;
  if (e.deltaY !== undefined) return e.deltaY < 0 ? 1 : e.deltaY > 0 ? -1 : null;
  if (e.key === '+' || e.key === '=') return 1;
  if (e.key === '-' || e.key === '_') return -1;
  return e.key === '0' ? 0 : null;
}

export const READER_CHANNELS = Object.freeze({
  doc: 'drydock-reader:doc',
  copy: 'drydock-reader:copy',
  close: 'drydock-reader:close',
  open: 'drydock-reader:open',
  zoom: 'drydock-reader:zoom',
} as const);

/** What the welcome in an empty window shows as chosen. */
export interface WelcomeState {
  units: Units;
  previewKeys: KeySet;
  emulate3Button: boolean;
  /** Whether Drydock asks once a day for a newer version; left out where this build has no updater, and then no box shows. */
  checkForUpdates?: boolean;
}

/** What the start page asks of main: its guide, Claude and keys buttons, and the first run's choices. */
export type WelcomeCall =
  | { do: 'guide' }
  | { do: 'claude' }
  | { do: 'preferences' }
  | { do: 'set'; units?: Units; previewKeys?: KeySet; emulate3Button?: boolean; checkForUpdates?: boolean };

/** A welcome call from the shell page, or null for anything else: only these fields with these values pass. */
export function welcomeCallOf(raw: unknown): WelcomeCall | null {
  if (raw === null || typeof raw !== 'object') return null;
  const o = raw as Record<string, unknown>;
  if (o.do === 'guide' || o.do === 'claude' || o.do === 'preferences') return { do: o.do };
  if (o.do !== 'set') return null;
  const out: WelcomeCall = { do: 'set' };
  if (o.units === 'm' || o.units === 'ft') out.units = o.units;
  if (o.previewKeys === 'classic' || o.previewKeys === 'modern') out.previewKeys = o.previewKeys;
  if (typeof o.emulate3Button === 'boolean') out.emulate3Button = o.emulate3Button;
  if (typeof o.checkForUpdates === 'boolean') out.checkForUpdates = o.checkForUpdates;
  return out;
}
