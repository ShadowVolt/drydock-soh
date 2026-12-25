// SPDX-License-Identifier: MIT
// The problem list's rules, without the DOM: which rows the list shows and in what order, what is new, where a
// row jumps to, which place comes next, and what Drydock can mend. The Launch tab itself is driven in the smoke test.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { causeRows, checksTabTitle, clickedKey, jumpTarget, nextIn, placeMark, placeNow, rowBadges, type CauseView, type ProblemRow } from '../src/renderer/checks/problem-list';
import { causeRemedies, mend, taken } from '../src/renderer/checks/mends';
import type { PreviewAnswer } from '../src/shared/doc-protocol';
import { escapeClearsMarkers } from '../src/renderer/view/markers';
import { frame } from '../src/renderer/view/camera-math';
import type { ChecksState } from '../src/renderer/document';
import type { Box } from '../src/renderer/view/ship-scene';
import { TEXT } from '../src/shared/text';
import { effectiveKeymap, KEYMAP, withKeys } from '../src/shared/keys';
import { loopDoc, loopHost, settle, versionOf } from './helpers/loop-host';
import { sampleBytes } from './helpers/sample';

/**
 * The fin moved 2 ft toward the hull, up against its side. Core still finds the fin outside the hull, now at a new
 * point, so the problem on part 2 has a new key: a new problem. (Moving the fin wholly inside the hull only resolves the
 * sample's outside-the-hull problem and adds none, with shape notes off, so it can't stand for "a move that makes one".)
 */
const finIntoHull = api.transformParts([2], api.translation([-2, 0, 0]));
const move = api.transformParts([1], api.translation([1, 0, 0]));

/** The list of `c` for the design `d`. */
const listOf = (c: ChecksState, d: api.Design): CauseView => causeRows(c, api.problemCauses(d, api.EMPTY_COMPANION, c.result!.problems))!;
/** Every problem in the list, whichever cause it is under. */
const rowsOf = (v: CauseView): ProblemRow[] => [...v.groups.flatMap((g) => g.rows), ...v.details].flatMap((r) => r.problems);

/** A Problem with the given fields; the rest filled. */
function problem(o: Partial<api.Problem>): api.Problem {
  return {
    id: 'test-problem', severity: 'error', blocksFinalize: false, source: 'designer', shownByGame: false,
    title: 'A problem', detail: 'What it is.', fix: 'What to do.', parts: [], ...o,
  } as api.Problem;
}

const sample = api.loadDesign(sampleBytes());
const someResult: api.CheckResult = api.allChecks(sample);

const state: ChecksState = {
  result: {
    ...someResult,
    problems: [
      problem({ id: 'door-states-missing', severity: 'note', parts: [2] }),
      problem({ id: 'post-unreachable', severity: 'warning', parts: [4] }),
      problem({ id: 'network-split', severity: 'warning', parts: [3] }),
      problem({ id: 'success', severity: 'note' }),
      problem({ id: 'no-helm', severity: 'error', blocksFinalize: true }),
    ],
    notCheckable: [],
  },
  newKeys: new Set<string>(),
  updating: false,
  failed: null,
};

/** The box of parts `ids` in `d`, from the api's faces; null when none has a face. */
function boxOfIds(d: api.Design, ids: readonly number[]): Box | null {
  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];
  for (const id of ids) {
    if (!api.getPart(d, id)) continue;
    for (const f of api.facesOf(d, id)) for (const t of f.tris) for (const c of t) for (let i = 0; i < 3; i++) {
      min[i] = Math.min(min[i]!, c.pos[i]!);
      max[i] = Math.max(max[i]!, c.pos[i]!);
    }
  }
  return min[0] === Infinity ? null : { min: min as unknown as api.Vec3, max: max as unknown as api.Vec3 };
}

describe('the problem list', () => {
  it('has a line a cause: what stops the ship first, the details apart, and nothing of what is well', () => {
    const v = listOf(state, sample);
    expect(v.groups.map((g) => [g.weight, g.rows.map((r) => [r.cause.id, r.problems.map((p) => p.problem.id)])])).toEqual([
      ['stops', [['no-helm', ['no-helm']]]],
      ['breaks', [['network-split', ['network-split', 'post-unreachable']]]],
    ]);
    expect(v.details.map((r) => r.cause.id)).toEqual(['door-states-missing']);
    expect([v.ready, v.stops]).toEqual(['no', 1]);
    expect(v.fine).toContain('size');
    expect(v.fine).not.toContain('systems');
    expect(checksTabTitle(api.problemCauses(sample, api.EMPTY_COMPANION, state.result!.problems))).toBe(TEXT.frame.launchTabCount(2));
  });

  it('what the user ignores is in no group, count or walk, and stands under Ignored with its way back', async () => {
    const h = await loopHost(sampleBytes());
    const { problems } = state.result!;
    const found = (c: api.Companion): api.ProblemCauses => api.problemCauses(sample, c, problems);
    const first = causeRows(state, found(api.EMPTY_COMPANION))!;
    const split = first.groups[1]!.rows[0]!;
    // Two places: none is meant until one is looked at. What stops the ship can't be ignored at all.
    expect(placeMark(split, null)).toBeNull();
    expect([placeMark(first.groups[0]!.rows[0]!, 0), first.groups[0]!.rows[0]!.cause.ignore.all]).toEqual([null, []]);

    await h.companionEdit(api.setIgnored([placeMark(split, 0)!], true));
    const v = causeRows(state, found(h.companion))!;
    expect(v.groups[1]!.rows[0]!.problems.map((p) => p.problem.id)).toEqual(['post-unreachable']);
    expect(v.ignored.map((x) => [x.ignored.kind, x.problems.map((p) => p.id)])).toEqual([[false, ['network-split']]]);

    // The kind takes the place in; one step each, and undo gives back the one before.
    const { ignored } = h.companion;
    await h.companionEdit(api.setIgnored(split.cause.ignore.all, true));
    const w = causeRows(state, found(h.companion))!;
    expect([w.groups.map((g) => g.weight), w.ignored.length, checksTabTitle(found(h.companion))]).toEqual([['stops'], 1, TEXT.frame.launchTabCount(1)]);
    await h.undo();
    expect(h.companion.ignored).toEqual(ignored);
    await h.redo();
    await h.companionEdit(api.setIgnored(w.ignored[0]!.ignored.marks, false));
    expect(h.companion.ignored).toBeUndefined();
  });

  it('every check has its words, with no number, part number or dash in them', () => {
    const ids = [...Object.keys(api.PROBLEM_IDS), ...Object.keys(api.INTERIOR_CHECKS)];
    expect(ids.filter((id) => !TEXT.causes.words[id])).toEqual([]);
    for (const [id, w] of Object.entries(TEXT.causes.words)) {
      expect(w.title, id).not.toMatch(/\d|\u2014|[.]$/);
      expect(`${w.play} ${w.fix}`, id).not.toMatch(/\bpart \d|\u2014|\bft\b/);
    }
  });

  it("what is new is the last change's, and nothing is new right after opening", async () => {
    const h = await loopHost(sampleBytes()); await settle();
    const news = (): ProblemRow[] => rowsOf(listOf(h.checks, h.design)).filter((r) => r.isNew);
    expect(h.checks.result).not.toBeNull(); // added: the first result is in
    expect(news()).toEqual([]);
    await h.edit('Move', [finIntoHull]); await settle(); expect(news().length).toBeGreaterThan(0);
    await h.edit('Rename', [api.setDesignProperties({ name: 'R' })]); await settle(); expect(news()).toEqual([]);
  });

  it('a jump selects the parts that exist and are drawn, and frames them with the points', () => {
    const t = jumpTarget(problem({ parts: [1, 99], points: [[40, 0, 0]] }), (id) => id === 1, () => true, () => ({ min: [-10, -20, -5], max: [10, 20, 5] }));
    expect(t.select).toEqual([1]); expect(t.frame).toEqual({ min: [-10, -20, -5], max: [40, 20, 5] }); expect(t.said).toBe(TEXT.checks.partsGone(1));
    expect(t.points).toEqual([[40, 0, 0]]); // added
  });

  it('a problem about a part the view does not draw is still framed by its points', () => {
    const t = jumpTarget(problem({ parts: [1], points: [[40, 0, 0]] }), () => true, () => false, () => null);
    expect(t.select).toEqual([]); expect(t.frame).toEqual({ min: [35, -5, -5], max: [45, 5, 5] }); expect(t.said).toBe(TEXT.checks.notDrawn(1));
  });

  it('a jump leaves hidden and locked parts out of the selection, says how to show them, and frames them still', () => {
    const boxes: Record<number, Box> = { 1: { min: [0, 0, 0], max: [1, 1, 1] }, 2: { min: [5, 0, 0], max: [6, 1, 1] }, 3: { min: [0, 9, 0], max: [1, 10, 1] } };
    const boxOf = (ids: readonly number[]): Box | null => (ids.length ? { min: [Math.min(...ids.map((i) => boxes[i]!.min[0])), Math.min(...ids.map((i) => boxes[i]!.min[1])), 0], max: [Math.max(...ids.map((i) => boxes[i]!.max[0])), Math.max(...ids.map((i) => boxes[i]!.max[1])), 1] } : null);
    // Some of them: part 2 hidden, part 3 locked; part 1 alone is selected, and the frame holds all three.
    const some = jumpTarget(problem({ parts: [1, 2, 3] }), () => true, () => true, boxOf, { hidden: (id) => id === 2, locked: (id) => id === 3, keymap: KEYMAP });
    expect(some.select).toEqual([1]);
    expect(some.frame).toEqual({ min: [0, 0, 0], max: [6, 10, 1] });
    expect(some.said).toBe(withKeys(TEXT.checks.hiddenOrLocked(2, true), KEYMAP));
    expect(some.said).toContain(`${TEXT.keys.alt}+H`);
    // All of them: nothing selected, the parts still framed; the key follows a rebinding.
    const km = effectiveKeymap([{ action: 'object.showHidden', context: 'object', chords: [{ code: 'KeyJ', alt: true }] }]);
    const all = jumpTarget(problem({ parts: [2] }), () => true, () => true, boxOf, { hidden: () => true, keymap: km });
    expect(all.select).toEqual([]);
    expect(all.frame).toEqual({ min: [5, 0, 0], max: [6, 1, 1] });
    expect(all.said).toBe(withKeys(TEXT.checks.hiddenOrLocked(1, true), km));
    expect(all.said).toContain(`${TEXT.keys.alt}+J`);
  });

  it('a jump to parts only locked names no key; parts outside local view are left out of the frame with the local view key', () => {
    const boxes: Record<number, Box> = { 1: { min: [0, 0, 0], max: [1, 1, 1] }, 2: { min: [5, 0, 0], max: [6, 1, 1] }, 3: { min: [0, 9, 0], max: [1, 10, 1] } };
    const boxOf = (ids: readonly number[]): Box | null => (ids.length ? { min: [Math.min(...ids.map((i) => boxes[i]!.min[0])), Math.min(...ids.map((i) => boxes[i]!.min[1])), 0], max: [Math.max(...ids.map((i) => boxes[i]!.max[0])), Math.max(...ids.map((i) => boxes[i]!.max[1])), 1] } : null);
    // Only locked: Alt+H wouldn't help, so no key sentence.
    const locked = jumpTarget(problem({ parts: [1, 2] }), () => true, () => true, boxOf, { locked: (id) => id === 2, keymap: KEYMAP });
    expect(locked.select).toEqual([1]);
    expect(locked.frame).toEqual({ min: [0, 0, 0], max: [6, 1, 1] });
    expect(locked.said).toBe(TEXT.checks.hiddenOrLocked(1, false));
    // In local view on part 1: part 3 is outside it (and hidden too), left out of the frame, with the local view key.
    const km = effectiveKeymap([{ action: 'view.localView', context: 'window', chords: [{ code: 'KeyL', alt: true }] }]);
    const local = jumpTarget(problem({ parts: [1, 3] }), () => true, () => true, boxOf, { outside: (id) => id === 3, hidden: (id) => id === 3, keymap: km });
    expect(local.select).toEqual([1]);
    expect(local.frame).toEqual({ min: [0, 0, 0], max: [1, 1, 1] });
    expect(local.said).toBe(withKeys(TEXT.checks.outsideLocal(1), km));
    expect(local.said).toContain(`${TEXT.keys.alt}+L`);
    // Both kinds at once: two sentences.
    const both = jumpTarget(problem({ parts: [1, 2, 3] }), () => true, () => true, boxOf, { outside: (id) => id === 3, locked: (id) => id === 2, keymap: KEYMAP });
    expect(both.said).toBe(`${TEXT.checks.hiddenOrLocked(1, false)} ${withKeys(TEXT.checks.outsideLocal(1), KEYMAP)}`);
  });

  it('a problem with nothing left to show selects nothing and frames nothing', () => {
    const t = jumpTarget(problem({ parts: [99] }), () => false, () => true, () => null);
    expect(t).toEqual({ select: [], points: [], frame: null, said: TEXT.checks.partsGone(1) });
  });

  it('a row clicked while the list is updating acts on the list shown', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null); await h.edit('Move', [finIntoHull]); await settle();
    const shown = rowsOf(listOf(h.checks, h.design)).find((r) => r.problem.parts.includes(2))!;
    expect(shown).toBeDefined(); // added
    doc.checker.hold(); await h.edit('Delete', [api.deletePart(2)]); expect(h.checks.updating).toBe(true);
    // added: the list still shows the row, though its part is gone from the design
    expect(rowsOf(listOf(h.checks, h.design)).some((r) => r.key === shown.key)).toBe(true);
    const has = (id: number) => h.design.parts.some((p) => p.id === id);
    const t = jumpTarget(shown.problem, has, () => true, (ids) => boxOfIds(h.design, ids));
    expect(t.select).not.toContain(2); expect(t.said).toBe(TEXT.checks.partsGone(1));
    expect(t.frame).not.toBeNull(); // added: the problem's point still frames it
    doc.checker.release(); await settle();
  });

  it('edits made while a check runs leave the list dimmed, and the results that come show in order, ending on the newest', async () => {
    const doc = loopDoc(); const { host: h } = await doc.open(sampleBytes(), null); await settle();
    const seen: { version: number; updating: boolean }[] = []; h.onChecks(() => seen.push({ version: versionOf(h), updating: h.checks.updating }));
    doc.checker.hold(); for (let i = 0; i < 3; i++) await h.edit('Move', [move]);
    expect(h.checks.updating).toBe(true); for (let i = 0; i < 3; i++) { doc.checker.release(); await settle(); }
    const vs = seen.map((s) => s.version).filter((v, i, a) => i === 0 || v !== a[i - 1]);
    expect([...vs].sort((a, b) => a - b)).toEqual(vs); expect(vs.at(-1)).toBe(4); expect(seen.at(-1)!.updating).toBe(false);
    expect(seen.slice(0, -1).every((s) => s.updating)).toBe(true);   // dimmed until the newest is in
  });

  it('the place looked at is found again by its key, and once mended the next step takes what follows it', () => {
    const row = (key: string): ProblemRow => ({ key, problem: problem({}), isNew: false });
    const before = ['a', 'b', 'b', 'c'].map(row);
    expect(placeNow(before, { key: 'b', at: 2 })).toBe(2); // the second of one key stays the second
    expect(placeNow(before, { key: 'c', at: 0 })).toBe(3);
    expect(placeNow(['a', 'c'].map(row), { key: 'b', at: 1 })).toBeNull();
    // Round and round.
    expect([nextIn(3, 0, 0, 1), nextIn(3, 2, 0, 1), nextIn(3, 0, 0, -1)]).toEqual([1, 0, 2]);
    // None in use: a cause just opened starts at its first or its last; after a mend at 1 the next is the new 1, the previous 0.
    expect([nextIn(3, null, 0, 1), nextIn(3, null, 0, -1)]).toEqual([0, 2]);
    expect([nextIn(2, null, 1, 1), nextIn(2, null, 1, -1), nextIn(1, null, 1, 1)]).toEqual([1, 0, 0]);
  });

  it('a remedy has the places it can mend, and Fix All leaves out the ones core refuses', async () => {
    const row = (o: Partial<api.Problem>): ProblemRow => ({ key: JSON.stringify(o), problem: problem(o), isNew: false });
    const rows = [row({ id: 'void-not-closed', repair: 'close-void-shell' }), row({ id: 'void-faces-not-planar' }), row({ id: 'void-not-closed', repair: 'close-void-shell', parts: [4] })];
    expect(causeRemedies(rows, new Map())).toEqual([{ by: 'close-void-shell', word: TEXT.launch.mend['close-void-shell'], at: [0, 2] }]);
    expect(causeRemedies([row({ id: 'volumes-over-hull' })], new Map()).map((r) => r.by)).toEqual(['fitVolumes']);
    // Every repair has its words in the app.
    expect(Object.keys(api.REPAIRS).filter((id) => !TEXT.launch.mend[id])).toEqual([]);

    const edits = [1, 2, 3].map((id) => api.deletePart(id));
    const asked: number[] = [];
    const host = {
      preview: async (list: readonly api.Edit[]): Promise<PreviewAnswer> => {
        asked.push(list.length);
        const at = list.findIndex((e) => e.args[0] === 2);
        return at < 0 ? { ok: true, parts: [], removed: [], added: [], notes: [], triangles: 0 } : { ok: false, refused: 'no', index: at };
      },
    };
    expect(await taken(host, [api.deletePart(9)], edits)).toEqual({ kept: [edits[0], edits[2]], left: 1, why: 'no' });
    expect(asked).toEqual([4, 3]);
  });

  it('a ship with nothing wrong is ready for the game, and one that could not be checked is not said to be', () => {
    const clean = (complete: boolean): ChecksState => ({
      result: { ...someResult, complete, problems: [], notCheckable: [{ id: 'thumbnail-size', reason: 'Server only.', blocksFinalize: false }] },
      newKeys: new Set<string>(), updating: false, failed: null,
    });
    const v = listOf(clean(true), sample);
    expect([v.groups, v.details, v.ready, v.stops]).toEqual([[], [], 'yes', 0]);
    expect(v.notChecked).toEqual([{ id: 'thumbnail-size', reason: 'Server only.', blocksFinalize: false }]);
    expect(listOf(clean(false), sample).ready).toBe('unsure');
    expect(causeRows({ ...clean(true), result: null }, null)).toBeNull();
  });

  it('a row that blocks finalize says so, a not-checked row too, and a new one is marked new', () => {
    expect(rowBadges({ isNew: false, blocksFinalize: false })).toEqual([]);
    expect(rowBadges({ isNew: true, blocksFinalize: false })).toEqual([{ cls: 'new', text: TEXT.checks.isNew }]);
    expect(rowBadges({ isNew: false, blocksFinalize: true })).toEqual([{ cls: 'blocks', text: TEXT.checks.blocksFinalize }]);
    expect(rowBadges({ isNew: true, blocksFinalize: true }).map((b) => b.cls)).toEqual(['new', 'blocks']);
  });

  it('a click whose row was rebuilt between press and release goes to the row pressed', () => {
    expect(clickedKey('k2', 'k1')).toBe('k2'); // released on a row: that row
    expect(clickedKey(null, 'k1')).toBe('k1'); // the row was replaced under the pointer: the one pressed
    expect(clickedKey(null, null)).toBeNull(); // a click on the list's empty space
  });

  it('tool.cancel (Esc by default) clears the markers, except in a text field or during a move, turn or resize', () => {
    expect(escapeClearsMarkers({ markers: 1, inField: false, transforming: false, boxing: false })).toBe(true);
    expect(escapeClearsMarkers({ markers: 0, inField: false, transforming: false, boxing: false })).toBe(false);
    expect(escapeClearsMarkers({ markers: 2, inField: true, transforming: false, boxing: false })).toBe(false);
    expect(escapeClearsMarkers({ markers: 2, inField: false, transforming: true, boxing: false })).toBe(false);
  });

  it("tool.cancel during a box drag (or B's wait) cancels the box first and leaves the markers", () => {
    expect(escapeClearsMarkers({ markers: 2, inField: false, transforming: false, boxing: true })).toBe(false);
  });

  it('a point very far from the ship is framed without breaking the camera', () => {
    const t = jumpTarget(problem({ parts: [1], points: [[1e12, 0, 0]] }), () => true, () => true, () => ({ min: [-10, -20, -5], max: [10, 20, 5] }));
    expect(t.frame).toEqual({ min: [-10, -20, -5], max: [1e12, 20, 5] });
    const o = frame({ target: [0, 0, 0], distance: 60, yaw: 0.6, pitch: 0.35, ortho: false }, t.frame, 1.5);
    expect([...o.target, o.distance].every(Number.isFinite)).toBe(true);
    expect(o.distance).toBeLessThanOrEqual(1e6);
    // and a point that isn't a number is dropped, not framed
    const bad = jumpTarget(problem({ parts: [], points: [[NaN, 0, 0]] }), () => true, () => true, () => null);
    expect(bad).toEqual({ select: [], points: [], frame: null, said: null });
  });
});

describe('a Fix core refuses', () => {
  it("says so in plain words, with core's own in the tip", async () => {
    const said: unknown[][] = [];
    const host = {
      mark: 'm',
      companion: api.EMPTY_COMPANION,
      edit: async () => {
        throw Object.assign(new Error('join-network is not applicable: it would raise new warnings'), { name: 'SohError' });
      },
    };
    const problem = { id: 'walk-network-split', title: 'Split', parts: [], points: [] };
    await mend({ session: { host }, status: (...a: unknown[]) => void said.push(a) } as never, { by: 'join-network', word: 'Join the crew paths' }, [{ key: 'k', problem, isNew: false } as never]);
    expect(said).toEqual([[TEXT.launch.cantMend, 'problem', 'join-network is not applicable: it would raise new warnings']]);
  });
});
