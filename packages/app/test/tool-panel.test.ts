// SPDX-License-Identifier: MIT
// The hull tool panel's preview and Apply without the DOM (tool-run.ts): Apply commits a field's typed text first and
// previews it at once, so the edits it makes are always the ones a preview showed.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import type { PreviewAnswer } from '../src/shared/doc-protocol';
import { ToolRun } from '../src/renderer/model/tool-run';

const OK: PreviewAnswer = { ok: true, parts: [], removed: [], added: [], notes: [], triangles: 48 };

/** A run over one levels field, its preview answered by `answer` (the levels the edits carry → the answer). */
function setUp(answer: (levels: number) => PreviewAnswer | Promise<PreviewAnswer> = () => OK) {
  const values = { levels: 1, bad: false };
  const asked: number[] = [];
  const edits = (): api.Edit[] => [{ op: 'subdivideParts', args: [[2], { levels: values.levels }] } as api.Edit];
  const levelsOf = (e: readonly api.Edit[]): number => (e[0]!.args[1] as { levels: number }).levels;
  let answered = 0;
  const run: ToolRun = new ToolRun({
    edits,
    preview: async (e) => {
      asked.push(levelsOf(e));
      return answer(levelsOf(e));
    },
    blocked: () => values.bad,
    shown: () => {},
    answered: () => answered++,
    footer: () => {},
  });
  /** The panel's field: typed text, committed as leaving the field would (Apply's commitTyped). */
  const typed = (levels: number | 'bad') => (): boolean => {
    if (levels === 'bad') values.bad = true;
    else values.levels = levels;
    run.schedule();
    return true;
  };
  return { run, values, asked, levelsOf, typed, answers: () => answered };
}

describe('the tool panel: preview and Apply', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('Apply sends the shown preview when nothing is typed', async () => {
    const t = setUp();
    t.run.schedule();
    await vi.advanceTimersByTimeAsync(150);
    expect(t.run.canApply).toBe(true);
    const edits = await t.run.apply(() => false);
    expect(edits && t.levelsOf(edits)).toBe(1);
    expect(t.asked).toEqual([1]);
  });

  it('typed text and then Apply: the text is committed, previewed at once (no debounce), and the applied edit carries it', async () => {
    const t = setUp();
    t.run.schedule();
    await vi.advanceTimersByTimeAsync(150);
    // Levels 3 typed, Apply pressed without Enter: no timer is moved on, so a debounced preview would never come.
    const edits = await t.run.apply(t.typed(3));
    expect(t.asked).toEqual([1, 3]);
    expect(edits && t.levelsOf(edits)).toBe(3);
  });

  it('a typed value core refuses, then Apply: nothing is applied and the refusal is the answer shown', async () => {
    const t = setUp((levels) => (levels > 2 ? { ok: false, refused: 'edit 0 (subdivideParts): too many triangles', suggest: { op: 'subdivideParts', path: ['opts', 'levels'], value: 2 } } : OK));
    t.run.schedule();
    await vi.advanceTimersByTimeAsync(150);
    const before = t.answers();
    expect(await t.run.apply(t.typed(3))).toBeNull();
    expect(t.run.answer).toMatchObject({ ok: false, refused: /too many triangles/ });
    expect(t.answers()).toBe(before + 1);
    expect(t.run.canApply).toBe(false);
    // The panel stays usable: the value it names, previewed, applies.
    t.values.levels = 2;
    t.run.schedule();
    await vi.advanceTimersByTimeAsync(150);
    const edits = await t.run.apply(() => false);
    expect(edits && t.levelsOf(edits)).toBe(2);
  });

  it("a typed value outside the field's own limits, then Apply: nothing is asked or applied", async () => {
    const t = setUp();
    t.run.schedule();
    await vi.advanceTimersByTimeAsync(150);
    expect(await t.run.apply(t.typed('bad'))).toBeNull();
    expect(t.asked).toEqual([1]);
    expect(t.run.answer).toBeNull();
  });

  it('Apply pressed while a commit waits for its preview previews at once and applies that one', async () => {
    const t = setUp();
    t.run.schedule();
    await vi.advanceTimersByTimeAsync(150);
    t.values.levels = 2;
    t.run.schedule();
    // Apply stays enabled while the commit waits: a click flushes it.
    expect(t.run.canApply).toBe(true);
    const edits = await t.run.apply(() => false);
    expect(edits && t.levelsOf(edits)).toBe(2);
    expect(t.asked).toEqual([1, 2]);
  });

  it('Enter then Apply within the debounce: one preview, then the edits are applied', async () => {
    const t = setUp();
    t.run.schedule();
    await vi.advanceTimersByTimeAsync(150);
    // Enter commits levels 3; Apply is clicked before the 150 ms are up (nothing typed is left to commit).
    t.values.levels = 3;
    t.run.schedule();
    await vi.advanceTimersByTimeAsync(40);
    expect(t.run.canApply).toBe(true);
    const edits = await t.run.apply(() => false);
    expect(edits && t.levelsOf(edits)).toBe(3);
    expect(t.asked).toEqual([1, 3]);
    // The cancelled debounce does not ask again.
    await vi.advanceTimersByTimeAsync(500);
    expect(t.asked).toEqual([1, 3]);
  });

  it('a refused value committed, then Apply within the debounce: nothing applied, the refusal shown, Apply off', async () => {
    const t = setUp((levels) => (levels > 2 ? { ok: false, refused: 'too many triangles' } : OK));
    t.run.schedule();
    await vi.advanceTimersByTimeAsync(150);
    t.values.levels = 3;
    t.run.schedule();
    expect(await t.run.apply(() => false)).toBeNull();
    expect(t.run.answer).toMatchObject({ ok: false, refused: /too many/ });
    expect(t.run.canApply).toBe(false);
  });

  it('Apply pressed while a preview is running waits for it and applies it, asking once', async () => {
    let release: (a: PreviewAnswer) => void = () => {};
    const t = setUp((levels) => (levels === 3 ? new Promise<PreviewAnswer>((r) => (release = r)) : OK));
    t.run.schedule();
    await vi.advanceTimersByTimeAsync(150);
    t.values.levels = 3;
    t.run.schedule();
    await vi.advanceTimersByTimeAsync(150);
    expect(t.asked).toEqual([1, 3]);
    expect(t.run.canApply).toBe(true);
    const pressed = t.run.apply(() => false);
    release(OK);
    const edits = await pressed;
    expect(edits && t.levelsOf(edits)).toBe(3);
    expect(t.asked).toEqual([1, 3]);
  });

  it('an answer for older options is never applied', async () => {
    let release: (a: PreviewAnswer) => void = () => {};
    const t = setUp((levels) => (levels === 3 ? new Promise<PreviewAnswer>((r) => (release = r)) : OK));
    t.run.schedule();
    await vi.advanceTimersByTimeAsync(150);
    const pressed = t.run.apply(t.typed(3));
    // Another commit lands while Apply's preview is out: Apply's answer is for older options.
    t.values.levels = 4;
    t.run.schedule();
    release(OK);
    expect(await pressed).toBeNull();
  });

  it('a failed preview (rejected, thrown, or stale with the worker gone) says so, and the next good one lets Apply go again', async () => {
    const failures: (() => PreviewAnswer | Promise<PreviewAnswer>)[] = [
      () => Promise.reject(new Error('the worker went away')),
      () => {
        throw new Error('posting failed');
      },
      () => ({ ok: false, stale: true }),
    ];
    for (const fail of failures) {
      let broken = true;
      const t = setUp(() => (broken ? fail() : OK));
      t.run.schedule();
      await vi.advanceTimersByTimeAsync(150);
      expect(t.run.foot).toBe('failed');
      expect(t.run.waiting).toBe(false);
      expect(t.run.canApply).toBe(false);
      expect(await t.run.apply(() => false)).toBeNull();
      // A field changed: the preview comes, Apply goes, and the footer has the count again.
      broken = false;
      t.values.levels = 2;
      t.run.schedule();
      expect(t.run.foot).toBe('waiting');
      await vi.advanceTimersByTimeAsync(150);
      expect(t.run.foot).toBe('preview');
      expect(t.run.canApply).toBe(true);
    }
  });

  it('Apply refused as it is made (a step came first): the refusal is shown with its value, Apply is off, and the run goes on (final review m4)', async () => {
    const t = setUp();
    t.run.schedule();
    await vi.advanceTimersByTimeAsync(150);
    const edits = await t.run.apply(() => false);
    expect(edits).not.toBeNull();
    const before = t.answers();
    t.run.refused({ refused: 'too many triangles', suggest: { op: 'subdivideParts', path: ['opts', 'levels'], value: 2 } });
    expect(t.run.answer).toMatchObject({ ok: false, refused: 'too many triangles', suggest: { value: 2 } });
    expect(t.answers()).toBe(before + 1);
    expect(t.run.canApply).toBe(false);
    // A field changed: the preview is asked for again and Apply goes on.
    t.values.levels = 2;
    t.run.schedule();
    await vi.advanceTimersByTimeAsync(150);
    expect(t.run.canApply).toBe(true);
    expect(t.levelsOf((await t.run.apply(() => false))!)).toBe(2);
  });

  it("the footer's state: waiting, then updating once the preview is 150 ms late, then the preview or core's refusal", async () => {
    let release: (a: PreviewAnswer) => void = () => {};
    const t = setUp(() => new Promise<PreviewAnswer>((r) => (release = r)));
    expect(t.run.foot).toBe('none');
    t.run.schedule();
    expect(t.run.foot).toBe('waiting');
    await vi.advanceTimersByTimeAsync(300);
    expect(t.run.foot).toBe('updating');
    release({ ok: false, refused: 'no' });
    await vi.advanceTimersByTimeAsync(0);
    expect(t.run.foot).toBe('none');
  });
});
