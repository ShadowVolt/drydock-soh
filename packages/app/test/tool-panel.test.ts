// SPDX-License-Identifier: MIT
// The hull tool panel's preview and Apply without the DOM (tool-run.ts): Apply commits a field's typed text first and
// previews it at once, so the edits it makes are always the ones a preview showed.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { PreviewAnswer } from '../src/shared/doc-protocol';
import { TEXT } from '../src/shared/text';
import { CREASE_WEIGHT_KEY } from '../src/renderer/model/hull-tools';
import { ToolRun } from '../src/renderer/model/tool-run';
import { installFakeDom } from './helpers/fake-dom';
import { toolRig } from './helpers/tool-rig';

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

describe('ToolPanel UI parity controls', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    dom.restore();
  });

  it('filletParts omits the redundant inner .form when Largest (max) is chosen and restores it on Fixed', async () => {
    const r = await toolRig();
    await r.host.edit('second', [api.addPartOfType('Hull', { faces: api.box([3, -2, -2], [8, 2, 2]) })]);
    await r.settle();
    r.open('filletParts');
    // Initially Fixed (0): has an inner .form holding the length input for opts.radius.
    expect(r.rows.querySelectorAll('.form')).toHaveLength(1);
    expect(r.rows.querySelector('input[data-path="opts.radius"]')).not.toBeNull();
    // Switch to Largest (1): single-option const 'max' renders no inner .form container.
    r.rows.querySelector('.seg[data-path="opts.radius"]')!.querySelector('button[data-value="1"]')!.click();
    expect(r.rows.querySelectorAll('.form')).toHaveLength(0);
    expect(r.rows.querySelector('input[data-path="opts.radius"]')).toBeNull();
    // Switch back to Fixed (0): inner .form and length input return.
    r.rows.querySelector('.seg[data-path="opts.radius"]')!.querySelector('button[data-value="0"]')!.click();
    expect(r.rows.querySelectorAll('.form')).toHaveLength(1);
    expect(r.rows.querySelector('input[data-path="opts.radius"]')).not.toBeNull();
    r.dispose();
  });

  it('subdivideParts renders Crease weight (0..1, default 1) beside Sharp edges and enters edit/edges mode on Pick', async () => {
    const r = await toolRig({ mode: 'faces' });
    const edit = r.view.edit as { on: boolean; setMode?: (m: string) => void; toggle?: () => void };
    edit.on = false;
    const modeCalls: string[] = [];
    edit.toggle = () => { edit.on = !edit.on; };
    edit.setMode = (m: string) => { modeCalls.push(m); r.sel.setMode(m as 'edges'); };
    r.open('subdivideParts');
    const slider = r.rows.querySelector(`input[data-slider="${CREASE_WEIGHT_KEY}"]`)!;
    const input = r.rows.querySelector(`input[data-path="${CREASE_WEIGHT_KEY}"]`)!;
    expect(slider).not.toBeNull();
    expect(input).not.toBeNull();
    expect(slider.value).toBe('1');
    expect(input.value).toBe('1');
    // Dragging the slider updates the companion numeric field.
    slider.value = '0.4';
    slider.fire('input');
    expect(input.value).toBe('0.4');
    // Clicking Pick on Sharp edges enters edit mode in edges select mode and marks pickingInEdit.
    r.rows.querySelector('.prop[data-path="opts.creases"]')!.querySelector('button[data-action="pick"]')!.click();
    expect(edit.on).toBe(true);
    expect(modeCalls).toEqual(['edges']);
    expect(r.panel!.pickingInEdit).toBe(true);
    r.dispose();
  });

  it('cutPart hides opts.keepCutter on Shape cutters and reflects mode-aware defaults on Part cutters', async () => {
    const r = await toolRig();
    await r.host.edit('cutter', [api.addPartOfType('Hull', { faces: api.box([-1, -1, -8], [1, 1, 8]) })]);
    await r.settle();
    const parts = r.host.design.parts.map((p) => p.id);
    const sel = { ids: parts, active: parts[0]!, onChange: () => () => undefined };
    const host = r.host;
    r.close();
    const { ToolPanel } = await import('../src/renderer/model/tool-panel');
    const { hullTool } = await import('../src/renderer/model/hull-tools');
    const { KEYMAP } = await import('../src/shared/keys');
    const ctx = {
      view: r.view, session: { host }, status: () => undefined, units: () => 'ft', keymap: () => KEYMAP,
      gridSnap: () => ({ snapFt: 1, gridFt: 1 }), choices: { pivot: 'median' },
      selection: sel, actions: { register: () => () => undefined },
    };
    const panel = new ToolPanel(ctx as never, hullTool('cutPart'), () => panel.dispose());
    const el = panel.element as unknown as import('./helpers/fake-dom').FakeEl;
    const keepBox = () => el.querySelector('input[data-path="opts.keepCutter"]');
    const modeSelect = () => el.querySelector('select[data-path="opts.mode"]')!;
    // Default mode is pocket (0): keepCutter is visible and checked.
    expect(keepBox()).not.toBeNull();
    expect(keepBox()!.checked).toBe(true);
    // Switch mode to subtract (2): keepCutter reflects false.
    modeSelect().value = '2';
    modeSelect().fire('change');
    expect(keepBox()!.checked).toBe(false);
    // Switch mode to union (4): keepCutter reflects false.
    modeSelect().value = '4';
    modeSelect().fire('change');
    expect(keepBox()!.checked).toBe(false);
    // Switch mode to hole (1) and intersect (3): keepCutter reflects true.
    modeSelect().value = '1';
    modeSelect().fire('change');
    expect(keepBox()!.checked).toBe(true);
    modeSelect().value = '3';
    modeSelect().fire('change');
    expect(keepBox()!.checked).toBe(true);
    // Switch cutter to Shape (1): opts.keepCutter is hidden.
    el.querySelector('.seg[data-path="cutter#form"]')!.querySelector('button[data-value="1"]')!.click();
    expect(keepBox()).toBeNull();
    panel.dispose();
    r.dispose();
  });

  it('conformToSurface auto-targets enclosing Hull, opens More options, and supports target dropdown & two-part selection', async () => {
    const r = await toolRig();
    const { ToolPanel } = await import('../src/renderer/model/tool-panel');
    const { hullTool } = await import('../src/renderer/model/hull-tools');
    const { KEYMAP } = await import('../src/shared/keys');
    const [a] = r.host.design.parts.map((p) => p.id) as [number];
    const listeners = new Set<() => void>();
    const sel = {
      ids: [a] as number[],
      active: a as number | null,
      onChange: (fn: () => void) => (listeners.add(fn), () => void listeners.delete(fn)),
    };
    const ctx = {
      view: r.view, session: { host: r.host }, status: () => undefined, units: () => 'ft', keymap: () => KEYMAP,
      gridSnap: () => ({ snapFt: 1, gridFt: 1 }), choices: { pivot: 'median' },
      selection: sel, actions: { register: () => () => undefined },
    };
    // Only one part in the design: no target available, so idle hint shows.
    const lone = new ToolPanel(ctx as never, hullTool('conformToSurface'), () => lone.dispose());
    const loneEl = lone.element as unknown as import('./helpers/fake-dom').FakeEl;
    expect(loneEl.querySelector('[data-role="idle"]')?.text()).toBe(TEXT.toolPanel.hints.conformToSurface);
    lone.dispose();

    // Add a second Hull part: with only part `a` selected, Target surface auto-fills to `b` and More options is open.
    await r.host.edit('target', [api.addPartOfType('Hull', { faces: api.box([-8, -8, -8], [8, 8, -6]) })]);
    await r.settle();
    const b = r.host.design.parts.find((p) => p.id !== a)!.id;
    const panel = new ToolPanel(ctx as never, hullTool('conformToSurface'), () => panel.dispose());
    const el = panel.element as unknown as import('./helpers/fake-dom').FakeEl;
    expect(el.querySelector('[data-role="idle"]')).toBeNull();
    const targetSelect = el.querySelector('select[data-path="target"]');
    expect(targetSelect).not.toBeNull();
    expect(targetSelect!.value).toBe(String(b));
    // More options (opts.offset / opts.thickness / opts.faces) is opened from the start, with mouse sliders & direction presets.
    const more = el.querySelector('details.more[data-group="opts"]');
    expect(more).not.toBeNull();
    expect((more as unknown as { open: boolean }).open).toBe(true);
    expect(el.querySelector('input[data-slider="opts.offset"]')).not.toBeNull();
    expect(el.querySelector('input[data-slider="opts.thickness"]')).not.toBeNull();
    const dirSeg = el.querySelector('.seg[data-path="opts.direction#preset"]');
    expect(dirSeg).not.toBeNull();
    // Clicking Down sets opts.direction without showing raw X/Y/Z; clicking Custom reveals X/Y/Z.
    dirSeg!.querySelector('button[data-value="1"]')!.click();
    expect(el.querySelector('input[data-path="opts.direction.2"]')).toBeNull();
    el.querySelector('.seg[data-path="opts.direction#preset"]')!.querySelector('button[data-value="3"]')!.click();
    expect(el.querySelector('input[data-path="opts.direction.2"]')?.value).toBe('-1');
    // Changing the target dropdown updates target cleanly.
    targetSelect!.value = '';
    targetSelect!.fire('change');
    expect(el.querySelector('[data-role="idle"]')?.text()).toBe(TEXT.toolPanel.hints.conformToSurface);
    // Re-selecting via dropdown clears idle hint again.
    const nextSelect = el.querySelector('select[data-path="target"]')!;
    nextSelect.value = String(b);
    nextSelect.fire('change');
    expect(el.querySelector('[data-role="idle"]')).toBeNull();
    panel.dispose();
    r.dispose();
  });
});
