// SPDX-License-Identifier: MIT
// Finalize in the Launch column (Systems S1 Task 8): three stages over the document worker's pass, in a stand-in for the page's DOM.
// The host here is scripted (each pass waits until the test answers it), so a pass can be stopped, outdated by an edit
// or ticked again at a known moment; the bridge is scripted the same way. The last cases run the real worker and the
// real library service.
import { existsSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mountFinalize, type FinalizeBridge, type FinalizeDeps, type FinalizeHost, type FinalizeSession } from '../src/renderer/launch/finalize';
import type { FinalizeAnswer } from '../src/shared/doc-protocol';
import type { Question } from '../src/shared/ipc';
import type { LibraryOutcome } from '../src/shared/library';
import { TEXT } from '../src/shared/text';
import { partWords } from '../src/renderer/view/part-names';
import { pngDataUrl } from '../src/renderer/systems/dom';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { flush } from './helpers/fake-hook';
import { loopDoc, settle } from './helpers/loop-host';
import { sampleBytes } from './helpers/sample';

const PNG = new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]);
const FINAL = 'C:/ships/Morrigan.final.SoH';

const problem = (id: string, o: Partial<api.Problem> = {}): api.Problem => ({
  id, severity: 'error', blocksFinalize: true, source: 'game', shownByGame: true, title: `${id} title`, detail: `${id} detail`, fix: `${id} fix`, parts: [], ...o,
});
const checkOf = (problems: api.Problem[]): api.CheckResult =>
  ({ problems, report: null, calculated: null, notCheckable: [], finalizeBlocked: problems.some((p) => p.blocksFinalize), complete: true, memory: null, compressed: null }) as api.CheckResult;

const suggestion = (id: string, kind: 'core' | 'stacked', gain: number, near: number, by: 'outlines' | 'grid' | 'box' = 'outlines') => ({ id, kind, gain, near, from: [0, 0, 0], to: [2, 2, 2], by, part: {}, points: 0 });
const CORE = suggestion('core@0,0,0..2,2,2', 'core', 1_206_400, 3);
const STACK = suggestion('stacked-5@1,1,1..3,3,3', 'stacked', 88_000, 5);

type Plan = Extract<FinalizeAnswer, { ok: true }>['plan'];
const planOf = (o: Record<string, unknown> = {}): Plan =>
  ({
    offset: { offsetFt: [0.2 * 3.28084, -0.1 * 3.28084, 0.05 * 3.28084], gain: 412_880 }, passedOver: null, suggestions: [CORE, STACK], accepted: [],
    volume: { before: 89_094_560, after: 89_507_440 }, framework: { before: 7_814_360, after: 8_227_240 }, check: checkOf([problem('w', { severity: 'warning', blocksFinalize: false, title: 'A warning' })]),
    refusals: [], refusedAt: null, nearLimit: null, notes: [], ...o,
  }) as unknown as Plan;
const answerOf = (plan: Plan = planOf()): FinalizeAnswer => ({ ok: true, plan, bytes: new Uint8Array([1, 2, 3]), source: 'a'.repeat(64) });

/** A host whose passes wait for the test: each finalizePlan call is kept with its resolver. */
class ScriptHost implements FinalizeHost {
  readonly design = api.loadDesign(sampleBytes());
  companion = api.EMPTY_COMPANION;
  checks: { result: api.CheckResult | null; updating: boolean; failed: string | null } = { result: checkOf([]), updating: false, failed: null };
  passes: { accept: string[]; resolve(a: FinalizeAnswer): void; step(s: api.FinalizeStep): void }[] = [];
  /** Like the worker: a pass asked for while another is still running is refused at once, in the worker's words. */
  oneAtATime = false;
  private open = 0;
  stops = 0;
  edits: [string, api.Edit[]][] = [];
  private changeFns = new Set<(e: api.ChangeEvent) => void>();
  private checkFns = new Set<() => void>();
  finalizePlan(accept: readonly string[], onStep?: (s: api.FinalizeStep) => void): Promise<FinalizeAnswer> {
    if (this.oneAtATime && this.open > 0) return Promise.resolve({ ok: false, refused: TEXT.finalize.running });
    this.open += 1;
    return new Promise((resolve) => this.passes.push({ accept: [...accept], resolve: (a) => { this.open -= 1; resolve(a); }, step: (s) => onStep?.(s) }));
  }
  finalizeStop(): void {
    this.stops += 1;
  }
  onChange(fn: (e: api.ChangeEvent) => void): () => void {
    this.changeFns.add(fn);
    return () => void this.changeFns.delete(fn);
  }
  onChecks(fn: () => void): () => void {
    this.checkFns.add(fn);
    return () => void this.checkFns.delete(fn);
  }
  async edit(label: string, edits: readonly api.Edit[]): Promise<api.ChangeEvent | null> {
    this.edits.push([label, [...edits]]);
    return null;
  }
  /** The design changes (an edit, an undo): the listeners hear it. */
  change(e: api.ChangeEvent = { kind: 'design' } as api.ChangeEvent): void {
    for (const fn of [...this.changeFns]) fn(e);
  }
  /** The checks report that they are updating (the result kept), as after an edit. */
  setChecksUpdating(): void {
    for (const fn of [...this.checkFns]) fn();
  }
  setChecks(problems: api.Problem[]): void {
    this.checks = { result: checkOf(problems), updating: false, failed: null };
    for (const fn of [...this.checkFns]) fn();
  }
  get last() {
    return this.passes.at(-1)!;
  }
}

class Session implements FinalizeSession {
  host: ScriptHost;
  path: string | null = 'C:/ships/Morrigan.SoH';
  name = 'Morrigan';
  dirty = false;
  saves = 0;
  saveResult = true;
  private fns = new Set<() => void>();
  constructor(host: ScriptHost) {
    this.host = host;
  }
  async save(): Promise<boolean> {
    this.saves += 1;
    if (this.saveResult) {
      this.dirty = false;
      this.path ??= 'C:/ships/Morrigan.SoH';
    }
    return this.saveResult;
  }
  onState(fn: () => void): () => void {
    this.fns.add(fn);
    return () => void this.fns.delete(fn);
  }
  rename(name: string): void {
    this.name = name;
    for (const fn of [...this.fns]) fn();
  }
  swap(to: ScriptHost): void {
    this.host = to;
    for (const fn of [...this.fns]) fn();
  }
}

/** A bridge that records what the dialog asked and answers as scripted; a library save waits for the test. */
class Bridge implements FinalizeBridge {
  asked: Question[] = [];
  answers: number[] = [];
  writes: { bytes: Uint8Array; source: string }[] = [];
  notes: (string | null)[] = [];
  writeResult: { ok: true; path: string } | { ok: false; text: string } = { ok: true, path: FINAL };
  copy: string | null = null;
  wants: [string, boolean][] = [];
  previews = 0;
  previewResult: { png: Uint8Array } | { error: string } = { png: PNG };
  saved: { o: { mode: string; gamePicture: boolean }; resolve(o: LibraryOutcome): void }[] = [];
  cancels = 0;
  statusFns = new Set<(s: never, text: string) => void>();
  saidFns = new Set<(t: string) => void>();
  async ask(q: Question): Promise<number> {
    this.asked.push(q);
    return this.answers.shift() ?? 0;
  }
  async writeFinalCopy(bytes: Uint8Array, source: string, notes: string | null) {
    this.writes.push({ bytes, source });
    this.notes.push(notes);
    return this.writeResult;
  }
  async finalCopyOf(): Promise<string | null> {
    return this.copy;
  }
  async libraryStatus() {
    return { status: { kind: 'checking' as const }, text: 'Game: checking...' };
  }
  libraryWant(what: 'panel' | 'box', on: boolean): void {
    this.wants.push([what, on]);
  }
  onLibraryStatus(fn: (s: never, text: string) => void): () => void {
    this.statusFns.add(fn);
    return () => void this.statusFns.delete(fn);
  }
  onLibrarySaid(fn: (t: string) => void): () => void {
    this.saidFns.add(fn);
    return () => void this.saidFns.delete(fn);
  }
  /** What main answers when Save to Library asks for a hook folder. */
  folder: { ready: boolean; text: string | null } = { ready: true, text: null };
  async libraryFolder() {
    return this.folder;
  }
  async libraryPreview() {
    this.previews += 1;
    return this.previewResult;
  }
  librarySave(o: { mode: 'anywhere' | 'designer'; gamePicture: boolean }): Promise<LibraryOutcome> {
    return new Promise((resolve) => this.saved.push({ o, resolve }));
  }
  async libraryCancel(): Promise<string> {
    this.cancels += 1;
    this.saved.at(-1)?.resolve({ kind: 'stopped', text: TEXT.library.withdrawn, lines: [] });
    return TEXT.library.withdrawn;
  }
  say(t: string): void {
    for (const fn of this.saidFns) fn(t);
  }
}

describe('the Finalize dialog', () => {
  let dom: ReturnType<typeof installFakeDom>;
  let parent: FakeEl;
  let host: ScriptHost;
  let session: Session;
  let bridge: Bridge;
  let said: string[];
  let jumps: [string, api.Problem][];
  let shown: [readonly number[], readonly number[]][];
  let tells: number;
  let checksOpened: number;
  let game: [string, string | null][];

  beforeEach(() => {
    dom = installFakeDom();
    parent = new FakeEl('section');
    host = new ScriptHost();
    session = new Session(host);
    bridge = new Bridge();
    said = [];
    jumps = [];
    shown = [];
    tells = 0;
    checksOpened = 0;
    game = [];
  });
  afterEach(() => dom.restore());

  const dialog = () => {
    const deps: FinalizeDeps = {
      parent: parent as never, session, bridge, status: (t: string) => void said.push(t), tellView: () => void (tells += 1),
      showCause: (key, first) => void jumps.push([key, first]), showBox: (a, b) => void shown.push([a, b]), openChecks: () => void (checksOpened += 1),
      gameStatus: (key, text) => void game.push([key, text]),
    };
    return mountFinalize(deps);
  };
  const q = (sel: string): FakeEl => {
    const e = parent.querySelector(sel);
    if (!e) throw new Error(`no ${sel}`);
    return e;
  };
  const all = (sel: string): FakeEl[] => parent.querySelectorAll(sel);
  const shownNow = (sel: string): boolean => {
    for (let e: FakeEl | null = parent.querySelector(sel); e; e = e.parent) if (e.hidden) return false;
    return parent.querySelector(sel) !== null;
  };
  const click = async (sel: string): Promise<void> => {
    q(sel).click();
    await flush();
  };
  /** The pass is answered, and the dialog has drawn it. */
  const answer = async (a: FinalizeAnswer = answerOf()): Promise<void> => {
    host.last.resolve(a);
    await flush();
  };
  /** Opens the dialog on a design with nothing blocking, and answers the pass: stage 2 shows. */
  const toPlan = async (plan: Plan = planOf()) => {
    const d = dialog();
    const done = d.openFinalize();
    await flush();
    await answer(answerOf(plan));
    return { d, done };
  };
  const toWritten = async () => {
    const r = await toPlan();
    await click('.write');
    return r;
  };

  it('unsaved changes ask, and Cancel writes nothing', async () => {
    session.dirty = true;
    bridge.answers = [1];
    const d = dialog();
    const out = await d.openFinalize();
    expect(bridge.asked).toHaveLength(1);
    expect(bridge.asked[0]!.message).toBe(TEXT.finalize.saveAsk('Morrigan'));
    expect(bridge.asked[0]!.buttons).toEqual([TEXT.buttons.save, TEXT.buttons.cancel]);
    expect(out.kind).toBe('closed');
    expect(session.saves).toBe(0);
    expect(host.passes).toEqual([]);
    expect(bridge.writes).toEqual([]);
    expect(parent.hidden).toBe(true);
  });

  it('closing mid-pass and opening again at once waits for the old pass to end, and the new pass is not refused as running', async () => {
    host.oneAtATime = true;
    const d = dialog();
    void d.openFinalize();
    await flush();
    expect(host.passes).toHaveLength(1);
    await d.close(); // the worker ends the old pass at its next step, not at once
    void d.openFinalize();
    await flush();
    expect(host.passes, 'the new pass waits for the old answer').toHaveLength(1);
    host.passes[0]!.resolve({ ok: false, refused: TEXT.finalize.stopped });
    await flush();
    expect(host.passes).toHaveLength(2);
    expect(q('.stage-two').text()).not.toContain(TEXT.finalize.running);
    await answer();
    expect(shownNow('.stage-two')).toBe(true);
    expect(parent.text()).not.toContain(TEXT.finalize.running);
  });

  it("stage 1's list stays on screen, and its rows stay the same elements, while the checks update after an edit", async () => {
    const over = problem('volumes-over-hull', { title: 'Volumes over the hull.' });
    const other = problem('hull-separate', { parts: [4, 5], title: 'A hull part is apart.' });
    host.checks = { result: checkOf([over, other]), updating: false, failed: null };
    const d = dialog();
    void d.openFinalize();
    await flush();
    const before = all('.refusal');
    expect(before).toHaveLength(2);
    // An edit: the checks are updating. The list is still there, with the checking line beside it.
    host.checks = { result: host.checks.result, updating: true, failed: null };
    host.change();
    host.setChecksUpdating();
    expect(shownNow('.refusal')).toBe(true);
    expect(all('.refusal')).toEqual(before);
    // The new result: the same rows are updated in place, and the one that no longer applies goes.
    host.setChecks([other]);
    expect(all('.refusal')).toHaveLength(1);
    expect(all('.refusal')[0]).toBe(before[1]);
    expect(shownNow('.refusal')).toBe(true);
  });

  it('Save at the question saves, then the pass starts', async () => {
    session.dirty = true;
    bridge.answers = [0];
    const d = dialog();
    void d.openFinalize();
    await flush();
    expect(session.saves).toBe(1);
    expect(host.passes).toHaveLength(1);
  });

  it('a design with no file gets Save As, and Cancel there closes the dialog', async () => {
    session.path = null;
    session.saveResult = false;
    const d = dialog();
    const out = await d.openFinalize();
    expect(session.saves).toBe(1);
    expect(bridge.asked).toEqual([]);
    expect(out.kind).toBe('closed');
    expect(host.passes).toEqual([]);
    session.saveResult = true;
    const again = dialog().openFinalize();
    await flush();
    expect(host.passes).toHaveLength(1);
    void again;
  });

  it('stage 1 lists what refuses Finalize, a line a cause, each row leads to its cause, and a clean design goes straight to the pass', async () => {
    const over = problem('volumes-over-hull', { parts: [], title: 'Volumes over the hull.', detail: 'The volumes add up to more than the hull.' });
    const other = problem('hull-separate', { parts: [4, 5], title: 'A hull part is apart.' });
    const warn = problem('w', { severity: 'warning', blocksFinalize: false });
    host.checks = { result: checkOf([over, other, warn]), updating: false, failed: null };
    const d = dialog();
    void d.openFinalize();
    await flush();
    expect(shownNow('.stage-one')).toBe(true);
    expect(shownNow('.stage-two')).toBe(false);
    expect(all('.refusal').map((r) => r.dataset.key)).toHaveLength(2);
    const apart = TEXT.causes.words['hull-separate']!.title;
    expect(q('.stage-one').text()).toContain(apart);
    expect(q('.stage-one').text()).not.toContain('A warning');
    // Only a row for volumes-over-hull offers Fit to hull volume, in the words that say who refuses it.
    const fits = all('.fit').filter((b) => !b.hidden);
    expect(fits).toHaveLength(1);
    expect(fits[0]!.textContent).toBe(TEXT.systems.fit);
    expect(fits[0]!.parent!.dataset.key).toContain('volumes-over-hull');
    expect(shownNow('.fit-note')).toBe(true);
    // A row jumps to its place.
    const row = all('.refusal').find((r) => r.text().includes(apart))!;
    row.querySelector('.show')!.click();
    expect(jumps.map(([key, p]) => [key, p.id])).toEqual([['cause hull-separate', 'hull-separate']]);
    expect(host.passes).toEqual([]);
  });

  it('Fit to hull volume is one undo step, and the list updates after it', async () => {
    host.checks = { result: checkOf([problem('volumes-over-hull'), problem('other')]), updating: false, failed: null };
    const d = dialog();
    void d.openFinalize();
    await flush();
    q('.fit').click();
    await flush();
    expect(host.edits).toHaveLength(1);
    expect(host.edits[0]![0]).toBe(TEXT.systems.label.fit);
    expect(host.edits[0]![1].map((e) => e.op)).toEqual(['fitVolumes']);
    // The check comes back without it: the list holds the one row left, and no new pass has started.
    host.change();
    host.setChecks([problem('other')]);
    await flush();
    expect(all('.refusal')).toHaveLength(1);
    expect(all('.fit').filter((b) => !b.hidden)).toHaveLength(0);
    expect(host.passes).toEqual([]);
  });

  it('more rows than fit are counted, with a way to the list of problems', async () => {
    host.checks = { result: checkOf(Array.from({ length: 9 }, (_, i) => problem(`p${i}`))), updating: false, failed: null };
    const d = dialog();
    void d.openFinalize();
    await flush();
    expect(all('.refusal').length).toBeLessThan(9);
    expect(q('.more').text()).toContain(String(9 - all('.refusal').length));
    await click('.open-checks');
    expect(checksOpened).toBe(1);
  });

  it('volumes over the hull stay in sight with their Fit, however many refusals come before them', async () => {
    // The final fix wave's smoke finding: a hull-only design has eight refusals before volumes-over-hull, so the row and
    // its Fit fell past the rows shown. It comes first; the others keep their order.
    const before = Array.from({ length: 8 }, (_, i) => problem(`p${i}`));
    host.checks = { result: checkOf([...before, problem('volumes-over-hull')]), updating: false, failed: null };
    const d = dialog();
    void d.openFinalize();
    await flush();
    const keys = all('.refusal').map((r) => r.dataset.key!);
    expect(keys[0]).toContain('volumes-over-hull');
    expect(keys.slice(1).map((k) => before.findIndex((p) => k.includes(p.id)))).toEqual(keys.slice(1).map((_, i) => i));
    expect(all('.fit').filter((b) => !b.hidden)).toHaveLength(1);
    // Nine problems, six rows: the three left out are all of the others, counted once, in the words for three.
    expect(keys).toHaveLength(6);
    expect(q('.more').text()).toBe(TEXT.finalize.moreRows(3));
  });

  it('the count beside the rows is exact when volumes over the hull sit among the rest', async () => {
    host.checks = { result: checkOf([...Array.from({ length: 6 }, (_, i) => problem(`p${i}`)), problem('volumes-over-hull')]), updating: false, failed: null };
    const d = dialog();
    void d.openFinalize();
    await flush();
    expect(all('.refusal')).toHaveLength(6);
    expect(q('.more').text()).toBe(TEXT.finalize.moreRows(1));
  });

  it('fixing the last refusal opens stage 2', async () => {
    host.checks = { result: checkOf([problem('hull-separate')]), updating: false, failed: null };
    const d = dialog();
    void d.openFinalize();
    await flush();
    expect(host.passes).toEqual([]);
    host.setChecks([]);
    await flush();
    expect(host.passes).toHaveLength(1);
    expect(shownNow('.stage-two')).toBe(true);
    expect(shownNow('.stage-one')).toBe(false);
  });

  it("a pass that refuses at the start puts the worker's refusals on stage 1", async () => {
    const d = dialog();
    void d.openFinalize();
    await flush();
    await answer({ ok: false, refusals: [problem('not-checked-x', { title: 'A check could not run.' })] });
    expect(shownNow('.stage-one')).toBe(true);
    expect(q('.stage-one').text()).toContain('A check could not run.');
  });

  it('the pass shows its step with Stop; Stop leaves no file', async () => {
    const d = dialog();
    const done = d.openFinalize();
    await flush();
    host.last.step({ kind: 'offset', done: 0, of: 4, within: { done: 3, of: 12 } } as api.FinalizeStep);
    expect(q('.progress').text()).toContain(TEXT.finalize.step.offset);
    expect(q('.progress').text()).toContain('3');
    expect(shownNow('.stop')).toBe(true);
    await click('.stop');
    expect(host.stops).toBe(1);
    await answer({ ok: false, refused: TEXT.finalize.stopped });
    expect(bridge.writes).toEqual([]);
    expect(q('.progress').text()).toContain(TEXT.finalize.stoppedLine);
    expect(shownNow('.write')).toBe(false);
    // Start again runs the pass again.
    await click('.again');
    expect(host.passes).toHaveLength(2);
    await d.close();
    expect((await done).kind).toBe('closed');
  });

  it('stage 2 shows the offset, the suggestions unticked with their gain, the volume, the framework and the checks', async () => {
    await toPlan();
    expect(q('.offset-line').text()).toContain('412,880');
    expect(q('.offset-line').text()).toContain('+0.200');
    expect(q('.offset-line').text()).toContain('-0.100');
    expect(shownNow('.next-best')).toBe(false);
    const rows = all('.suggestion');
    expect(rows.map((r) => r.dataset.id)).toEqual([CORE.id, STACK.id]);
    for (const r of rows) expect(r.querySelector('.tick')!.checked).toBe(false);
    expect(rows[0]!.text()).toContain(TEXT.finalize.coreRow(partWords(host.design, host.companion, 3) ?? TEXT.finalize.aHull));
    expect(rows[0]!.text()).toContain('1,206,400');
    // A stacked box says the gain is the same space counted twice, in its own row.
    expect(rows[1]!.text()).toContain(TEXT.finalize.stackedWhy.outlines);
    expect(rows[0]!.text()).not.toContain(TEXT.finalize.stackedWhy.outlines);
    expect(q('.volume-line').text()).toBe(TEXT.finalize.volumeAfter('89,507,440', '89,094,560'));
    expect(q('.framework-line').text()).toBe(TEXT.finalize.frameworkAfter('7,814,360', '8,227,240'));
    expect(q('.checks-line').text()).toBe(TEXT.finalize.checksHead);
    expect(q('.check-list').text()).toContain(TEXT.causes.groups.breaks);
    expect(q('.check-list').text()).toContain('A warning');
    expect(q('.write').textContent).toBe(TEXT.finalize.write('Morrigan.final.SoH'));
    // Show frames a box in the view, and is only a preview.
    rows[0]!.querySelector('.show')!.click();
    expect(shown).toHaveLength(1);
    expect(host.edits).toEqual([]);
  });

  it("stage 2 counts what is ignored as the list's Ignored line does, also what the pass's checks don't have", async () => {
    const three = ['w1', 'w2', 'w3'].map((id) => problem(id, { severity: 'warning', blocksFinalize: false }));
    const marks = api.problemCauses(host.design, api.EMPTY_COMPANION, three).causes.flatMap((c) => c.ignore.all);
    host.companion = { ...api.EMPTY_COMPANION, ignored: marks };
    host.checks = { result: checkOf(three), updating: false, failed: null };
    expect(api.problemCauses(host.design, host.companion, three).ignored).toHaveLength(3);
    await toPlan(planOf({ check: checkOf([three[0]!]) }));
    expect(q('.plan').text()).toContain(TEXT.finalize.ignoredToo(3));
  });

  it('when the next best offset was used, stage 2 says so with both gains', async () => {
    await toPlan(planOf({ passedOver: { gain: 520_000 } }));
    expect(q('.next-best').hidden).toBe(false);
    expect(q('.next-best').text()).toBe(TEXT.finalize.offsetNextBest('412,880', '520,000'));
  });

  it('with no offset, the notes say why', async () => {
    await toPlan(planOf({ offset: null, notes: ['No offset under a meter gives the hulls more grid points.'] }));
    expect(q('.offset-line').text()).toBe(TEXT.finalize.offsetNone);
    expect(q('.notes').text()).toContain('No offset under a meter');
  });

  it('ticking, unticking and ticking again gives the first result, and the boxes are not rebuilt', async () => {
    await toPlan();
    const tick = q('.tick');
    const first = q('.plan').text();
    // Tick: the pass runs again with that id, and the box stays the same element.
    tick.checked = true;
    tick.fire('change');
    await flush();
    expect(host.passes).toHaveLength(2);
    expect(host.last.accept).toEqual([CORE.id]);
    expect(q('.stale').hidden).toBe(false);
    await answer(answerOf(planOf({ accepted: [CORE.id], volume: { before: 89_094_560, after: 90_713_840 } })));
    expect(q('.tick')).toBe(tick);
    expect(q('.plan').text()).not.toBe(first);
    expect(q('.tick').checked).toBe(true);
    // Untick, and tick again: the same answers as before.
    tick.checked = false;
    tick.fire('change');
    await flush();
    expect(host.last.accept).toEqual([]);
    await answer(answerOf(planOf()));
    expect(q('.plan').text()).toBe(first);
    tick.checked = true;
    tick.fire('change');
    await flush();
    expect(host.last.accept).toEqual([CORE.id]);
    expect(q('.tick')).toBe(tick);
  });

  it('a tick made while a pass runs is not lost: the pass runs again after it', async () => {
    await toPlan();
    const tick = q('.tick');
    tick.checked = true;
    tick.fire('change');
    await flush();
    const second = all('.tick')[1]!;
    second.checked = true;
    second.fire('change');
    await flush();
    expect(host.passes).toHaveLength(2);
    await answer(answerOf(planOf({ accepted: [CORE.id] })));
    expect(host.passes).toHaveLength(3);
    expect(host.last.accept.sort()).toEqual([CORE.id, STACK.id].sort());
    expect(shownNow('.write')).toBe(true);
    expect(q('.write').disabled).toBe(true);
  });

  it('an edit during the pass starts over and says so', async () => {
    const d = dialog();
    void d.openFinalize();
    await flush();
    expect(host.passes).toHaveLength(1);
    session.dirty = true;
    host.change();
    await flush();
    expect(host.stops).toBe(1);
    // The worker answers the old pass stale; the dialog starts over from the saved design, and asks to save again.
    await answer({ ok: false, stale: true });
    expect(q('.note').text()).toBe(TEXT.finalize.restarted);
    expect(bridge.asked).toHaveLength(1);
    expect(session.saves).toBe(1);
    expect(host.passes).toHaveLength(2);
    await answer(answerOf());
    expect(shownNow('.write')).toBe(true);
  });

  it('a tick in the guide starts nothing over: the pass goes on, and the ship is saved before its copy is written and sent', async () => {
    const tick = (): void => {
      session.dirty = true;
      host.change({ kind: 'companion', keys: ['guide'] });
    };
    void dialog().openFinalize();
    await flush();
    tick();
    await flush();
    expect(host.stops).toBe(0);
    await answer();
    expect(host.passes).toHaveLength(1);
    await click('.write');
    expect(bridge.asked).toHaveLength(1);
    expect([session.saves, bridge.writes.length]).toEqual([1, 1]);
    tick();
    await flush();
    expect(q('.stale-note').hidden).toBe(true);
    await click('.send');
    expect([session.saves, bridge.saved.length]).toEqual([2, 1]);
  });

  it('after a tick in the guide, a save the user cancels writes nothing and says so', async () => {
    await toPlan();
    session.dirty = true;
    session.saveResult = false;
    host.change({ kind: 'companion', keys: ['guide'] });
    await click('.write');
    expect(bridge.writes).toEqual([]);
    expect(parent.text()).toContain(TEXT.finalize.unsaved);
    expect(shownNow('.write')).toBe(true);
  });

  it('an edit while the plan is shown sends the dialog back to the start, saying why, and nothing is written', async () => {
    await toPlan();
    session.dirty = true;
    host.change();
    await flush();
    expect(q('.note').text()).toBe(TEXT.finalize.restarted);
    expect(bridge.writes).toEqual([]);
    expect(shownNow('.write')).toBe(false);
  });

  it("an answer for an earlier design is never shown over a later one: another design in the tab starts the dialog over", async () => {
    const d = dialog();
    void d.openFinalize();
    await flush();
    const old = host.last;
    const other = new ScriptHost();
    session.swap(other);
    await flush();
    old.resolve(answerOf(planOf({ notes: ['from the old design'] })));
    await flush();
    expect(parent.text()).not.toContain('from the old design');
    expect(other.passes).toHaveLength(1);
    void d;
  });

  it("Write writes the pass's copy, once, and stage 3 names the file", async () => {
    await toPlan();
    const w = q('.write');
    w.click();
    w.click();
    await flush();
    expect(bridge.writes).toHaveLength(1);
    expect(bridge.writes[0]!.bytes).toEqual(new Uint8Array([1, 2, 3]));
    expect(bridge.writes[0]!.source).toBe('a'.repeat(64));
    expect(shownNow('.stage-three')).toBe(true);
    expect(q('.wrote').text()).toBe(TEXT.finalize.wrote('Morrigan.final.SoH', 'Morrigan'));
  });

  it("the near-limit question's No writes nothing, and Yes writes", async () => {
    const near = problem('compressed-size-near-limit', { severity: 'warning', blocksFinalize: false, detail: 'Drydock counts 13,912,004 of 14,000,000 bytes.' });
    await toPlan(planOf({ nearLimit: near }));
    bridge.answers = [1];
    await click('.write');
    expect(bridge.asked).toHaveLength(1);
    expect(bridge.asked[0]!.detail ?? bridge.asked[0]!.message).toContain('13,912,004');
    expect(bridge.writes).toEqual([]);
    expect(shownNow('.stage-two')).toBe(true);
    bridge.answers = [0];
    await click('.write');
    expect(bridge.writes).toHaveLength(1);
    expect(shownNow('.stage-three')).toBe(true);
  });

  it('a failed write stays on stage 2 with the reason, and Write works again', async () => {
    await toPlan();
    bridge.writeResult = { ok: false, text: TEXT.finalize.writeFailed('Morrigan.final.SoH', 'The disk is full.') };
    await click('.write');
    expect(shownNow('.stage-two')).toBe(true);
    expect(q('.error').text()).toContain('The disk is full.');
    expect(q('.write').disabled).toBe(false);
    bridge.writeResult = { ok: true, path: FINAL };
    await click('.write');
    expect(bridge.writes).toHaveLength(2);
    expect(shownNow('.stage-three')).toBe(true);
  });

  it('a copy the pass refused at its end shows the refusals and cannot be written', async () => {
    await toPlan(planOf({ refusals: [problem('compressed-size-exceeded', { title: 'Too big.' })], refusedAt: 'check' }));
    expect(q('.refused').text()).toContain(TEXT.finalize.refusedAfter(TEXT.finalize.step.check));
    expect(q('.refused').text()).toContain(TEXT.causes.words['compressed-size-exceeded']!.title);
    expect(shownNow('.write')).toBe(false);
  });

  it('Save to library asks for a folder first while the hook has none, and sends nothing without one', async () => {
    await toWritten();
    bridge.folder = { ready: false, text: null };
    await click('.send');
    expect(bridge.saved).toEqual([]);
    expect(q('.outcome-text').text()).toContain(TEXT.launch.noFolder);
    bridge.folder = { ready: true, text: null };
    await click('.send');
    expect(bridge.saved).toHaveLength(1);
  });

  it('stage 3 shows the thumbnail with Reframe, the mode and Save to library', async () => {
    await toWritten();
    expect(bridge.previews).toBe(1);
    expect(q('.thumb-img').src).toContain('data:image/png;base64,');
    expect(bridge.wants).toContainEqual(['box', true]);
    await click('.reframe');
    expect(tells).toBeGreaterThanOrEqual(2);
    expect(bridge.previews).toBe(2);
    expect(q('.send').textContent).toBe(TEXT.finalize.saveToLibrary);
    // The mode is From anywhere unless chosen; the game's picture is a choice of designer mode only.
    expect(q('.mode').value).toBe('anywhere');
    expect(shownNow('.game-picture')).toBe(false);
    q('.mode').value = 'designer';
    q('.mode').fire('change');
    expect(shownNow('.game-picture')).toBe(true);
  });

  it('a picture that cannot be made is said, and the file is still there', async () => {
    bridge.previewResult = { error: TEXT.library.noView };
    await toWritten();
    expect(q('.thumb-error').text()).toContain(TEXT.library.noView);
    expect(shownNow('.send')).toBe(true);
  });

  it('with no game running, Save sends nothing and names the file', async () => {
    await toWritten();
    await click('.send');
    expect(bridge.saved).toHaveLength(1);
    bridge.saved[0]!.resolve({ kind: 'refused', text: TEXT.library.notRunning, lines: [] });
    await flush();
    expect(q('.outcome').text()).toContain(TEXT.library.notRunning);
    expect(q('.outcome').text()).toContain(TEXT.finalize.fileStays(FINAL));
    expect(shownNow('.send')).toBe(true);
    expect(q('.send').disabled).toBe(false);
  });

  it("while the game waits for the user, the dialog shows what the game is doing, and Stop waiting says the game's window stays open", async () => {
    await toWritten();
    await click('.send');
    expect(q('.waiting').text()).toContain(TEXT.finalize.waitingForGame);
    bridge.say(TEXT.library.waitingForYou);
    expect(q('.waiting').text()).toBe(TEXT.library.waitingForYou);
    expect(q('.stop-note').text()).toBe(TEXT.finalize.stopWaitingNote);
    // One press at a time: a second press of Save sends nothing more.
    q('.send').click();
    await flush();
    expect(bridge.saved).toHaveLength(1);
    expect(q('.send').disabled).toBe(true);
    await click('.stop-waiting');
    expect(bridge.cancels).toBe(1);
    expect(q('.outcome').text()).toContain(TEXT.library.withdrawn);
    expect(shownNow('.stop-waiting')).toBe(false);
  });

  it("the game's words are shown as text, never as markup", async () => {
    await toWritten();
    await click('.send');
    bridge.saved[0]!.resolve({ kind: 'notDone', text: 'Not saved <b>now</b>', lines: ['<img src=x onerror=alert(1)>', 'second'] });
    await flush();
    expect(q('.outcome').text()).toContain('<b>now</b>');
    expect(all('.outcome-line').map((l) => l.textContent)).toEqual(['<img src=x onerror=alert(1)>', 'second']);
    for (const e of parent.all()) expect(e.tagName).not.toBe('img.onerror');
    expect(parent.all().filter((e) => e.tagName === 'b')).toEqual([]);
  });

  it('a save the game takes shows its sentence and the report lines', async () => {
    await toWritten();
    await click('.send');
    expect(bridge.saved[0]!.o).toEqual({ mode: 'anywhere', gamePicture: false });
    bridge.saved[0]!.resolve({ kind: 'done', text: 'Saved to your library.', lines: ['Mass 1,000 t'] });
    await flush();
    expect(q('.outcome').text()).toContain('Saved to your library.');
    expect(all('.outcome-line')).toHaveLength(1);
  });

  it('an edit after the copy is written asks to Finalize again before anything is sent', async () => {
    await toWritten();
    session.dirty = true;
    host.change();
    await flush();
    expect(q('.stale-note').text()).toBe(TEXT.finalize.changedAfter);
    expect(shownNow('.send')).toBe(false);
    expect(shownNow('.finalize-again')).toBe(true);
    await click('.finalize-again');
    expect(host.passes).toHaveLength(2);
  });

  it('closing while the game waits stops the wait, and the status polling stops', async () => {
    const { d, done } = await toWritten();
    await click('.send');
    await d.close();
    expect(bridge.cancels).toBe(1);
    expect(bridge.wants.at(-1)).toEqual(['box', false]);
    expect((await done).kind).toBe('written');
  });

  it('the page going away withdraws a request the game has not taken', async () => {
    const { d } = await toWritten();
    await click('.send');
    d.dispose();
    await flush();
    expect(bridge.cancels).toBe(1);
  });

  it('a second open while one is open says one is running', async () => {
    const d = dialog();
    void d.openFinalize();
    await flush();
    const second = await d.openFinalize();
    expect(second).toEqual({ kind: 'refused', text: TEXT.finalize.running });
  });

  it('a design opened from a final copy is not finalized again', async () => {
    session.path = 'C:/ships/Morrigan.final.SoH';
    const out = await dialog().openFinalize();
    expect(out).toEqual({ kind: 'refused', text: TEXT.finalize.isFinalCopy('Morrigan.final.SoH') });
    expect(host.passes).toEqual([]);
  });

  it("the library panel's save with a current copy goes straight to stage 3, and with none runs Finalize first", async () => {
    bridge.copy = FINAL;
    const d = dialog();
    void d.openFinalize({ thenLibrary: true });
    await flush();
    expect(shownNow('.stage-three')).toBe(true);
    expect(host.passes).toEqual([]);
    await d.close();
    // The design changed since: the copy on record no longer stands, so the pass runs first.
    bridge.copy = null;
    void d.openFinalize({ thenLibrary: true });
    await flush();
    expect(host.passes).toHaveLength(1);
    // Unsaved changes count as changed, whatever main still holds.
    await d.close();
    bridge.copy = FINAL;
    session.dirty = true;
    void d.openFinalize({ thenLibrary: true });
    await flush();
    expect(bridge.asked.length).toBeGreaterThan(0);
  });

  it('Claude: the ids it ticks are run, the copy is written without a press, and the answer names what was added', async () => {
    const d = dialog();
    const done = d.openFinalize({ accept: [CORE.id], byClaude: true });
    await flush();
    expect(host.last.accept).toEqual([CORE.id]);
    await answer(answerOf(planOf({ accepted: [CORE.id] })));
    expect(bridge.writes).toHaveLength(1);
    const out = await done;
    expect(out.kind).toBe('written');
    if (out.kind !== 'written') throw new Error('not written');
    expect(out.path).toBe(FINAL);
    expect(out.lines?.join('\n')).toContain(TEXT.finalize.claudeAdded(CORE.id, '1,206,400'));
    expect(out.lines?.join('\n')).toContain('412,880');
    // The dialog stays open at stage 3 for the user.
    expect(shownNow('.stage-three')).toBe(true);
  });

  it('Claude: what refuses Finalize is the answer, listed, and nothing is written', async () => {
    host.checks = { result: checkOf([problem('hull-separate', { title: 'A hull part is apart.' })]), updating: false, failed: null };
    const out = await dialog().openFinalize({ byClaude: true });
    expect(out.kind).toBe('refused');
    expect(out.kind === 'refused' ? out.text : '').toContain('A hull part is apart.');
    expect(bridge.writes).toEqual([]);
  });

  // ---------------------------------------------------------------- fix round 1: the stale-mark and stop rules

  it('an answer that is fine but was made for an older design is never shown over the newer one', async () => {
    const d = dialog();
    void d.openFinalize();
    await flush();
    host.change();
    await flush();
    expect(host.stops).toBe(1);
    // The worker posted this answer before it saw the edit: it is not marked stale, only the page's own count knows.
    await answer(answerOf(planOf({ notes: ['from the old design'] })));
    expect(parent.text()).not.toContain('from the old design');
    expect(q('.note').text()).toBe(TEXT.finalize.restarted);
    expect(host.passes).toHaveLength(2);
    expect(shownNow('.write')).toBe(false);
    void d;
  });

  it('an answer the worker marks stale starts the dialog over even when the page saw no edit', async () => {
    const d = dialog();
    void d.openFinalize();
    await flush();
    await answer({ ok: false, stale: true });
    expect(q('.note').text()).toBe(TEXT.finalize.restarted);
    expect(host.passes).toHaveLength(2);
    void d;
  });

  it('closing in the middle of a pass stops it once, answers closed, and a late answer changes nothing', async () => {
    const d = dialog();
    const done = d.openFinalize();
    await flush();
    await d.close();
    expect(host.stops).toBe(1);
    expect((await done).kind).toBe('closed');
    await answer(answerOf());
    expect(parent.hidden).toBe(true);
    expect(bridge.writes).toEqual([]);
    expect(host.passes).toHaveLength(1);
  });

  it('the page going away in the middle of a pass stops it once', async () => {
    const d = dialog();
    const done = d.openFinalize();
    await flush();
    d.dispose();
    expect(host.stops).toBe(1);
    expect((await done).kind).toBe('closed');
  });

  it("an edit while the near-limit question is open writes nothing and starts the dialog over, saying why", async () => {
    const near = problem('compressed-size-near-limit', { severity: 'warning', blocksFinalize: false, detail: 'Drydock counts 13,912,004 of 14,000,000 bytes.' });
    await toPlan(planOf({ nearLimit: near }));
    bridge.ask = async (qn) => {
      bridge.asked.push(qn);
      host.change();
      return 0;
    };
    await click('.write');
    expect(bridge.writes).toEqual([]);
    expect(q('.note').text()).toBe(TEXT.finalize.restarted);
    expect(host.passes).toHaveLength(2);
    expect(shownNow('.write')).toBe(false);
    // The new pass is answered, and the question is asked again for the new copy.
    bridge.ask = async (qn) => (bridge.asked.push(qn), 0);
    await answer(answerOf(planOf({ nearLimit: near })));
    await click('.write');
    expect(bridge.writes).toHaveLength(1);
  });

  it("another design taking the tab while the near-limit question is open writes nothing from the old one", async () => {
    const near = problem('compressed-size-near-limit', { severity: 'warning', blocksFinalize: false, detail: 'near' });
    await toPlan(planOf({ nearLimit: near }));
    const other = new ScriptHost();
    bridge.ask = async () => {
      session.swap(other);
      return 0;
    };
    await click('.write');
    expect(bridge.writes).toEqual([]);
    expect(q('.note').text()).toBe(TEXT.finalize.restarted);
  });

  it('an edit while the copy is being written starts the dialog over instead of showing stage 3', async () => {
    await toPlan();
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    bridge.writeFinalCopy = async (bytes, source) => {
      bridge.writes.push({ bytes, source });
      await gate;
      return bridge.writeResult;
    };
    q('.write').click();
    await flush();
    host.change();
    await flush();
    release();
    await flush();
    expect(bridge.writes).toHaveLength(1);
    expect(q('.note').text()).toBe(TEXT.finalize.restarted);
    expect(shownNow('.stage-three')).toBe(false);
    expect(host.passes).toHaveLength(2);
  });

  it("a step from an earlier pass never shows over a later pass", async () => {
    const d = dialog();
    void d.openFinalize();
    await flush();
    const old = host.last;
    await click('.stop');
    await answer({ ok: false, refused: TEXT.finalize.stopped });
    await click('.again');
    expect(host.passes).toHaveLength(2);
    host.last.step({ kind: 'offset', done: 0, of: 4 } as api.FinalizeStep);
    old.step({ kind: 'check', done: 3, of: 4 } as api.FinalizeStep);
    expect(q('.progress').text()).not.toContain(TEXT.finalize.step.check);
    expect(q('.progress').text()).toContain(TEXT.finalize.step.offset);
    void d;
  });

  it('a change during the save question looks at the design again before the pass starts', async () => {
    host.checks = { result: checkOf([problem('hull-separate')]), updating: false, failed: null };
    const d = dialog();
    void d.openFinalize();
    await flush();
    let reply!: (n: number) => void;
    bridge.ask = (qn) => (bridge.asked.push(qn), new Promise<number>((r) => (reply = r)));
    session.dirty = true;
    host.setChecks([]);
    await flush();
    expect(bridge.asked).toHaveLength(1);
    // While the question is open, the user's edit brings a refusal back.
    host.change();
    host.setChecks([problem('hull-separate')]);
    await flush();
    reply(0);
    await flush();
    expect(session.saves).toBe(1);
    expect(host.passes).toEqual([]);
    expect(shownNow('.stage-one')).toBe(true);
    expect(all('.refusal')).toHaveLength(1);
    void d;
  });

  it('a save at stage 1 is asked each time it would write', async () => {
    host.checks = { result: checkOf([problem('volumes-over-hull')]), updating: false, failed: null };
    session.dirty = true;
    bridge.answers = [0, 0];
    const d = dialog();
    void d.openFinalize();
    await flush();
    expect(bridge.asked).toHaveLength(1);
    expect(session.saves).toBe(1);
    expect(shownNow('.stage-one')).toBe(true);
    // The user fixes the design in the main view; the list empties, and the save is asked again.
    session.dirty = true;
    host.change();
    host.setChecks([]);
    await flush();
    expect(bridge.asked).toHaveLength(2);
    expect(session.saves).toBe(2);
    expect(host.passes).toHaveLength(1);
    void d;
  });

  it('after an edit at stage 3 the save is asked again', async () => {
    session.dirty = true;
    bridge.answers = [0, 0];
    await toWritten();
    expect(bridge.asked).toHaveLength(1);
    session.dirty = true;
    host.change();
    await flush();
    await click('.finalize-again');
    expect(bridge.asked).toHaveLength(2);
  });

  it('after an edit at stage 3 nothing is sent, even by a press that gets through', async () => {
    await toWritten();
    host.change();
    await flush();
    q('.send').click();
    await flush();
    expect(bridge.saved).toEqual([]);
  });

  it("an older picture never replaces the one from the last Reframe", async () => {
    await toWritten();
    const gates: ((r: { png: Uint8Array }) => void)[] = [];
    bridge.libraryPreview = () => new Promise((r) => gates.push(r));
    await click('.reframe');
    await click('.reframe');
    const a = new Uint8Array([1, 1, 1]);
    const b = new Uint8Array([2, 2, 2]);
    gates[1]!({ png: b });
    await flush();
    gates[0]!({ png: a });
    await flush();
    expect(q('.thumb-img').src).toBe(pngDataUrl(b));
  });

  it('stage 1 follows an edit even when the checks send no event of their own', async () => {
    host.checks = { result: checkOf([problem('a'), problem('b')]), updating: false, failed: null };
    const d = dialog();
    void d.openFinalize();
    await flush();
    expect(all('.refusal')).toHaveLength(2);
    host.checks = { result: checkOf([problem('a')]), updating: false, failed: null };
    host.change();
    await flush();
    expect(all('.refusal')).toHaveLength(1);
    void d;
  });

  it("an edit takes back what the user ticked (Claude's ids too): the new pass starts from none", async () => {
    const d = dialog();
    void d.openFinalize({ accept: [CORE.id] });
    await flush();
    expect(host.last.accept).toEqual([CORE.id]);
    await answer(answerOf(planOf({ accepted: [CORE.id] })));
    host.change();
    await flush();
    expect(host.passes).toHaveLength(2);
    expect(host.last.accept).toEqual([]);
    void d;
  });

  it('a copy the pass refused cannot be written, even by a press that gets through', async () => {
    await toPlan(planOf({ refusals: [problem('compressed-size-exceeded', { title: 'Too big.' })], refusedAt: 'check' }));
    q('.write').click();
    await flush();
    expect(bridge.writes).toEqual([]);
  });

  it('a tick while a pass runs stops that pass, and the pass for the new set starts when it ends', async () => {
    await toPlan();
    const ticks = all('.tick');
    ticks[0]!.checked = true;
    ticks[0]!.fire('change');
    await flush();
    expect(host.passes).toHaveLength(2);
    expect(host.stops).toBe(0);
    ticks[1]!.checked = true;
    ticks[1]!.fire('change');
    await flush();
    expect(host.stops).toBe(1);
    // A third change in the same wait doesn't stop it again.
    ticks[1]!.checked = false;
    ticks[1]!.fire('change');
    await flush();
    expect(host.stops).toBe(1);
    ticks[1]!.checked = true;
    ticks[1]!.fire('change');
    await flush();
    await answer({ ok: false, refused: TEXT.finalize.stopped });
    expect(host.passes).toHaveLength(3);
    expect(host.last.accept.sort()).toEqual([CORE.id, STACK.id].sort());
    expect(q('.progress').text()).not.toContain(TEXT.finalize.stoppedLine);
    expect(q('.note').hidden).toBe(true);
  });

  it("the dialog's title follows the tab's design name, without starting over", async () => {
    const d = dialog();
    void d.openFinalize();
    await flush();
    expect(q('.title').text()).toBe(TEXT.finalize.title('Morrigan'));
    session.rename('Wren');
    await flush();
    expect(q('.title').text()).toBe(TEXT.finalize.title('Wren'));
    expect(host.passes).toHaveLength(1);
    expect(host.stops).toBe(0);
    void d;
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('the words: American spelling, the next best offset in the conditional, and no gain claimed when there is none', async () => {
    expect(TEXT.finalize.offsetNextBest('412,880', '520,000')).toBe('The best offset would add a check problem, so the next best was used: +412,880 m³ instead of +520,000 m³.');
    await toPlan(planOf({ offset: null, suggestions: [], volume: { before: 89_094_560, after: 89_094_560 }, framework: { before: 7_814_360, after: 7_814_360 } }));
    expect(q('.framework-line').text()).toContain('7,814,360');
    expect(q('.framework-line').text()).not.toMatch(/gain/i);
    expect(TEXT.finalize.frameworkAfter('7,814,360', '8,227,240')).toContain('The gain goes to the framework.');
  });

  it("the game's status shows in the status bar only while stage 3 is open", async () => {
    const { d } = await toWritten();
    expect(game.some(([, t]) => t !== null)).toBe(true);
    await d.close();
    expect(game.at(-1)).toEqual(['finalize', null]);
  });
});

// ------------------------------------------------------------------------------------------------ the real worker

const fixtures = process.env.SOH_FIXTURES ? resolve(process.env.SOH_FIXTURES) : resolve(__dirname, '../../../resources/Shores-of-Hazeron-v.7b2/Blueprints');
const SCOUT = join(fixtures, 'Spacecraft', 'Scout.SoH');
const itScout = existsSync(SCOUT) ? it : it.skip;

describe(`the Finalize dialog over the real worker${existsSync(SCOUT) ? '' : ' (skipped: Scout.SoH not found; set SOH_FIXTURES)'}`, () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  itScout("the working design's undo history, bytes and mark are the same before and after Finalize", async () => {
    const doc = loopDoc();
    const { host } = await doc.open(new Uint8Array(readFileSync(SCOUT)), null);
    await settle();
    const bridge = new Bridge();
    const session = { host, path: 'C:/ships/Scout.SoH', name: 'Scout', dirty: false, save: async () => true, onState: () => () => undefined } as unknown as FinalizeSession;
    const parent = new FakeEl('section');
    const d = mountFinalize({
      parent: parent as never, session, bridge, status: () => undefined, tellView: () => undefined, showCause: () => undefined, showBox: () => undefined, openChecks: () => undefined, gameStatus: () => undefined,
    });
    const before = { bytes: api.saveDesign(host.design), mark: host.mark, undo: host.undoLabel, redo: host.redoLabel, design: host.design };
    const done = d.openFinalize();
    // The checks come from the worker as they would on the page; wait for the pass to reach stage 2.
    const ready = (): boolean => {
      const w = parent.querySelector('.write');
      return w !== null && !w.hidden && !w.disabled;
    };
    for (let i = 0; i < 400 && !ready(); i++) await new Promise((r) => setTimeout(r, 50));
    expect(ready()).toBe(true);
    parent.querySelector('.write')!.click();
    await flush();
    expect(bridge.writes).toHaveLength(1);
    expect(host.design).toBe(before.design);
    expect(host.mark).toBe(before.mark);
    expect(host.undoLabel).toBe(before.undo);
    expect(host.redoLabel).toBe(before.redo);
    expect(api.saveDesign(host.design)).toEqual(before.bytes);
    await d.close();
    await done;
  }, 120_000);
});
