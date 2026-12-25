// SPDX-License-Identifier: MIT
// The guide panel's calls to main. Each is about the calling tab's own design; what a page sends is checked here, so
// the notes and the log get only steps that exist, short texts and numbers.
import { CHANNELS } from '../shared/ipc';
import { isGuideStep, NOTE_LIMIT, type DesignFigures, type GuideMove, type StepEnd } from '../shared/guide';
import type { GuideNotesStore } from './guide-notes';
import type { TabId } from './tabs';
import type { UsageLog } from './usage-log';

/** The longest label of a build. */
const LABEL_LIMIT = 80;

const isRecord = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const figure = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) && v >= 0 ? v : null);
const isEnd = (v: unknown): v is StepEnd => v === 'done' || v === 'skipped' || v === 'left';

function figuresOf(v: unknown): DesignFigures {
  const o = isRecord(v) ? v : {};
  return { parts: figure(o.parts) ?? 0, triangles: figure(o.triangles), bytes: figure(o.bytes), hullVolume: figure(o.hullVolume), problems: figure(o.problems) };
}

/** A move from the page, or null when it isn't one. */
export function guideMoveOf(raw: unknown): GuideMove | null {
  if (!isRecord(raw) || !(raw.step === null || isGuideStep(raw.step))) return null;
  if (raw.was === null) return { step: raw.step, was: null };
  if (!isRecord(raw.was) || !isGuideStep(raw.was.step) || !isEnd(raw.was.end)) return null;
  return { step: raw.step, was: { step: raw.was.step, end: raw.was.end, figures: figuresOf(raw.was.figures) } };
}

type IpcLike<E> = {
  handle(channel: string, fn: (e: E, ...args: unknown[]) => unknown): void;
  on(channel: string, fn: (e: E, ...args: unknown[]) => unknown): void;
};

/** Connects the panel's channels. `tabOf` answers the tab whose page's main frame called, or null for anything else. */
export function registerGuideIpc<E>(ipc: IpcLike<E>, tabOf: (e: E) => TabId | null, notes: GuideNotesStore, usage: UsageLog): void {
  const from = (e: E): TabId => {
    const tab = tabOf(e);
    if (tab === null) throw new Error('Not a design tab.');
    return tab;
  };
  ipc.handle(CHANNELS.guideNotes, (e) => notes.read(from(e)));
  ipc.handle(CHANNELS.guideSetNote, (e, step, text) => {
    const tab = from(e);
    if (!isGuideStep(step) || typeof text !== 'string') throw new Error('A note is text on a step of the guide.');
    return notes.write(tab, step, text.slice(0, NOTE_LIMIT));
  });
  ipc.on(CHANNELS.guideMoved, (e, raw) => {
    const tab = tabOf(e);
    const m = guideMoveOf(raw);
    if (tab !== null && m !== null) usage.step(tab, m);
  });
  ipc.handle(CHANNELS.usageStatus, (e) => usage.status(from(e)));
  ipc.handle(CHANNELS.usageStart, (e, label) => usage.start(from(e), typeof label === 'string' ? label.replace(/\s+/g, ' ').trim().slice(0, LABEL_LIMIT) : ''));
  ipc.handle(CHANNELS.usageLogging, (e, on) => usage.setLogging(from(e), on === true));
  ipc.handle(CHANNELS.usageDelete, (e) => usage.remove(from(e)));
  ipc.on(CHANNELS.usageShow, (e) => {
    const tab = tabOf(e);
    if (tab !== null) usage.show(tab);
  });
}
