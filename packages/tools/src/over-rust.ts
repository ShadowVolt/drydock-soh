// SPDX-License-Identifier: MIT
// The tools' questions answered by the Rust core, whose calls are ops of core-rs (rust/src/api/ops/tools.rs, ask.rs,
// doc.rs, trial.rs), for a bundle whose api is the Rust core's (questions.ts).
//
// Over Rust a step's edits hand the whole state on, so a script's trial is a trial design: each edit is run on what the
// one before left, and the undo step runs the same edits in the same order.
import { EMPTY_COMPANION, getPart, isHidden, isLocked, readPads, readSettings, settingSpecs, type Companion, type Design, type DesignDocument, type Edit } from '@drydock-soh/core/api';
import { CLAUDE, drop, op, SohError, type DocHandle, type On } from '@drydock-soh/core-rs';
import type { Pair, Step, ToolQuestions } from './questions';

/** A design alone, with nothing in its companion: whole or by its handle, as it comes. */
const alone = (design: Design): On => ({ design, companion: EMPTY_COMPANION } as unknown as On);
const both = ({ design, companion }: Pair): On => ({ design, companion } as unknown as On);

/** `trial` of a list. The core refuses one edit alone in its own words, and a list of it is refused by its number and name too. */
function listed(on: Pair, edits: readonly Edit[]): ReturnType<typeof trial> {
  try {
    return trial(on, edits);
  } catch (e) {
    if (edits.length === 1 && e instanceof SohError) throw new SohError(`edit 1 (${edits[0]!.op}): ${e.message}`, e.suggest);
    throw e;
  }
}

/** The state after `edits`, with nothing followed. The trial is let go at once; its two halves live on their own. */
function trial(on: Pair, edits: readonly Edit[]): ReturnType<ToolQuestions['applied']> {
  const made = op('trial.make', { on: both(on), edits: edits as never, companion: null, follow: false });
  try {
    if (!made.changed) return { ...on, change: made.event as never };
    const { design, companion } = op('read.state', { on: made.state });
    return { design: design as unknown as Design, companion: companion as unknown as Companion, change: made.event as never };
  } finally {
    drop(made.state);
  }
}

/** Whether following can change anything. */
const follows = (c: Companion): boolean => Object.keys(c.symmetry).length > 0 || Object.keys(c.links).length > 0;

/**
 * `v` with every byte list empty. A script asks for its step again at each edit it adds, and following reads no bytes, so
 * a list of edits that carry pictures doesn't cross with them each time.
 */
function light(v: unknown): unknown {
  if (v instanceof Uint8Array) return v.length ? new Uint8Array(0) : v;
  if (Array.isArray(v)) return v.map(light);
  // Only plain data: a design is an object that stands for one in the module, and crosses by its handle.
  if (v === null || typeof v !== 'object' || Object.getPrototypeOf(v) !== Object.prototype || Object.getOwnPropertySymbols(v).length) return v;
  return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, light(x)]));
}

const NOTHING = Object.freeze({ ran: [], skipped: [], mirrored: [] });

function step(on: Pair, edits: readonly Edit[], earlier?: { readonly step: Step | null; readonly ahead: Pair }): Step {
  const live = on.companion.symmetry;
  if (!follows(on.companion)) return { given: edits, picked: edits, inner: edits, wrapped: edits, followed: NOTHING, live };
  const done = earlier?.step?.picked ?? [];
  const more = edits.slice(done.length);
  const r = op('tools.step', { on: both(on), done: light(done) as Edit[] as never, more: light(more) as Edit[] as never, mirrored: earlier?.step?.followed.mirrored ?? [], now: earlier ? both(earlier.ahead) : null });
  const picked: Edit[] = [...done, ...more];
  for (const { at, edit } of r.picked) picked[at] = edit as unknown as Edit;
  let inner = picked;
  if (r.symmetry !== null) {
    inner = [...picked];
    for (const { at, edit } of r.inner) inner[at] = edit as unknown as Edit;
  }
  let wrapped: readonly Edit[] = picked;
  if (r.symmetry !== null) wrapped = [{ op: 'withSymmetry', args: [r.symmetry, inner] } as Edit];
  if (r.linked !== null) wrapped = [{ op: 'withLinked', args: [r.linked, wrapped] } as Edit];
  return { given: edits, picked, inner, wrapped, followed: r.followed, live };
}

const handle = (doc: DesignDocument): DocHandle => (doc as unknown as { readonly handle: DocHandle }).handle;
/** The document's own `edit` (core-rs api/document.ts), which tells its listeners as `apply` does. */
type RustDocument = { edit(ask: { edits: readonly Edit[]; companion: unknown; label: string; who: typeof CLAUDE; follow: boolean; listed: boolean; send: boolean }): { event: unknown; followed?: Step['followed'] } };
const run = (doc: DesignDocument, label: string, edits: readonly Edit[], companion: unknown, follow: boolean): ReturnType<RustDocument['edit']> =>
  (doc as unknown as RustDocument).edit({ edits, companion: companion ?? null, label, who: CLAUDE, follow, listed: true, send: false });

export const overRust: ToolQuestions = {
  partTable(d) {
    const t = op('ask.partTable', { on: alone(d) });
    // Those the file has; `triangles` there is what the game draws.
    return { ...t, triangles: t.stored };
  },
  part(d, id) {
    const p = getPart(d, id);
    return p && { id: p.id, type: p.type, group: p.header.group ?? '', archName: p.header.archName ?? '', bits: p.header.bits, hidden: isHidden(p), locked: isLocked(p) };
  },
  settings(d, id) {
    const p = getPart(d, id)!;
    return { values: readSettings(p), specs: settingSpecs(p), pads: readPads(p) };
  },
  shape: (d, part) => op('tools.shape', { on: alone(d), part }),
  topology: (d, part, state) => op('draw.topology', { on: alone(d), part, state }),
  symmetryPlane: (d, part, axis) => op('tools.symmetryPlane', { on: alone(d), part, axis }),
  facePoints: (d, part, elements) => op('tools.facePoints', { on: alone(d), part, elements }),
  sketches: (d) => op('tools.sketches', { on: alone(d) }),
  slotLibrary(d, slot) {
    const row = op('surface.paletteRows', { on: alone(d) })[slot];
    return row === undefined || row.shows === 'image' ? null : row.library;
  },
  between: (a, b) => op('tools.between', { before: alone(a), after: alone(b) }),
  /** Its list of parts is not made for this, only seen to be there. */
  isDesign(x): x is Design {
    const d = x as { designType?: unknown; headRest?: unknown };
    return (d.designType === 1 || d.designType === 2) && 'parts' in x && d.headRest instanceof Uint8Array;
  },
  joins: (now, before, only = null) => op('shapes.joins', { on: both(now), before: before && both(before), only }),
  joinPlace: (on, a, b, near) => op('shapes.joinPlace', { on: both(on), a, b, near }),
  section: (on, plane, parts) => op('shapes.section', { on: both(on), plane, parts }),
  sectionPicture: (on, plane, parts, reference, size) =>
    op('shapes.sectionPicture', { on: both(on), plane, parts, names: Object.entries(on.companion.names).map(([part, name]) => ({ part: Number(part), name })), reference, size }),
  apart: (on, a, b, points) => op('shapes.apart', { on: both(on), a, b, points }),
  volumes: (on, parts) => op('shapes.volumes', { on: both(on), parts }),
  profiles: (spec, size) => op('shapes.profiles', { spec, size }),
  sideBySide: (pictures) => op('shapes.sideBySide', { pictures }),
  markPlace: (picture, at, maxSide) => op('shapes.markPlace', { picture, at, maxSide }),
  referenceCamera: (picture) => op('shapes.camera', { picture }),
  weight: (d) => op('tools.weight', { on: alone(d) }),
  triangles: (d) => op('tools.triangles', { on: alone(d) }),

  step,
  trialRuns: () => ({
    one(pair, edit) {
      const { design, companion } = trial(pair, [edit]);
      return { design, companion };
    },
    build(made, last, ahead) {
      const wrapped = made.wrapped !== made.picked;
      const { design, companion } = wrapped ? trial(last, made.wrapped) : ahead;
      return { pair: { design, companion }, keep: () => {} };
    },
  }),
  applied: (on, edits) => ('list' in edits ? listed(on, edits.list) : trial(on, [edits.one])),

  edit(doc, label, edits, companion) {
    const live = (doc.companion as unknown as Companion).symmetry;
    const r = run(doc, label, edits, companion, true);
    return { change: r.event as never, symmetric: { followed: r.followed ?? NOTHING, live } };
  },
  applySteps: (doc, label, steps, companion) => run(doc, label, steps.flatMap((x) => x.wrapped), companion, false).event as never,
  prepared(doc, label, edits) {
    drop(op('trial.make', { on: handle(doc), edits: edits as never, companion: null, follow: false }).state);
    return () => run(doc, label, edits, null, false).event as never;
  },
  loadLayers(doc, files) {
    const { answer, loaded, trouble, older } = op('save.loadLayers', { doc: handle(doc), files, send: false });
    (doc as unknown as { took(a: typeof answer): unknown }).took(answer);
    return { loaded, trouble: trouble as never, older, became: answer?.became ?? [] };
  },
  close: (doc) => (doc as unknown as { close(): void }).close(),
};
