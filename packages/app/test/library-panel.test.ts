// SPDX-License-Identifier: MIT
// The Library panel (Systems S1 Task 8, after the 12-07 library plan's Task 6): the section under the project list. Over
// a scripted bridge in a stand-in for the page's DOM; the last cases put the Finalize dialog and the real library
// service with a fake hook behind it, for what only the whole chain shows: one request per press, one action at a time
// across two tabs, and nothing sent while no game answers.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { hashBytes } from '../src/main/file-guard';
import { LibraryService } from '../src/main/library/service';
import type { TabId } from '../src/main/tabs';
import { mountLibraryPanel, type LibraryPanelBridge } from '../src/renderer/library/library-panel';
import { mountFinalize, type FinalizeBridge, type FinalizeSession } from '../src/renderer/launch/finalize';
import { DEFAULT_SETTINGS } from '../src/shared/ipc';
import type { LibraryListView, LibraryOutcome, LibraryStatus } from '../src/shared/library';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { FakeClock, FakeHook, flush } from './helpers/fake-hook';

const ready = (o: Partial<Extract<LibraryStatus, { kind: 'ready' }>> = {}): LibraryStatus => ({ kind: 'ready', build: '2.0.9.1', inGame: true, inStudio: true, busy: false, waiting: null, offline: false, oldHook: false, ...o });
const PNG = api.render(api.newDesign('spacecraft', 'P'), { size: 32, view: 'top', labels: false });
const view = (o: Partial<LibraryListView> = {}): LibraryListView => ({
  designs: [{ id: 7, name: 'Wren <b>', state: 'ok', architect: 'Ann', thumbnail: PNG }, { id: 9, name: 'Tern', state: 'ok', architect: 'Bob', thumbnail: null }], text: null, nextIsRefresh: false, ...o,
});
const outcome = (o: Partial<LibraryOutcome> = {}): LibraryOutcome => ({ kind: 'done', text: 'Done.', lines: [], ...o });

class Bridge implements LibraryPanelBridge {
  status: LibraryStatus = ready();
  statusText: string = TEXT.library.status.inStudio;
  wants: [string, boolean][] = [];
  statusFns = new Set<(s: LibraryStatus, text: string) => void>();
  saidFns = new Set<(t: string) => void>();
  listedFns = new Set<(v: LibraryListView) => void>();
  lists: boolean[] = [];
  listAnswers: LibraryListView[] = [];
  listGate: Promise<void> | null = null;
  opens = 0;
  medias = 0;
  cancels = 0;
  openResolve: ((o: LibraryOutcome) => void) | null = null;
  mediaResolve: ((o: LibraryOutcome) => void) | null = null;
  async libraryStatus() {
    return { status: this.status, text: this.statusText };
  }
  libraryWant(what: 'panel' | 'box', on: boolean): void {
    this.wants.push([what, on]);
  }
  onLibraryStatus(fn: (s: LibraryStatus, text: string) => void): () => void {
    this.statusFns.add(fn);
    return () => void this.statusFns.delete(fn);
  }
  onLibrarySaid(fn: (t: string) => void): () => void {
    this.saidFns.add(fn);
    return () => void this.saidFns.delete(fn);
  }
  onLibraryListed(fn: (v: LibraryListView) => void): () => void {
    this.listedFns.add(fn);
    return () => void this.listedFns.delete(fn);
  }
  async libraryList(refresh: boolean): Promise<LibraryListView> {
    this.lists.push(refresh);
    if (this.listGate) await this.listGate;
    return this.listAnswers.shift() ?? view();
  }
  libraryOpen(): Promise<LibraryOutcome> {
    this.opens += 1;
    return new Promise((r) => (this.openResolve = r));
  }
  libraryMediaSave(): Promise<LibraryOutcome> {
    this.medias += 1;
    return new Promise((r) => (this.mediaResolve = r));
  }
  async libraryCancel(): Promise<string> {
    this.cancels += 1;
    return '';
  }
  push(s: LibraryStatus, text: string): void {
    this.status = s;
    this.statusText = text;
    for (const fn of [...this.statusFns]) fn(s, text);
  }
}

describe('the Library panel', () => {
  let dom: ReturnType<typeof installFakeDom>;
  let bridge: Bridge;
  let host: FakeEl;
  let said: string[];
  let game: [string, string | null][];
  let saves: number;
  let prefs: number;

  beforeEach(() => {
    dom = installFakeDom();
    bridge = new Bridge();
    host = new FakeEl('details');
    said = [];
    game = [];
    saves = 0;
    prefs = 0;
  });
  afterEach(() => dom.restore());

  const panel = () =>
    mountLibraryPanel(host as never, { bridge, status: (t: string) => void said.push(t), gameStatus: (k, t) => void game.push([k, t]), saveToLibrary: () => void (saves += 1), openPreferences: () => void (prefs += 1) });
  const q = (sel: string): FakeEl => {
    const e = host.querySelector(sel);
    if (!e) throw new Error(`no ${sel}`);
    return e;
  };
  const shown = (sel: string): boolean => {
    const e = host.querySelector(sel);
    for (let x = e; x; x = x.parent) if (x.hidden) return false;
    return e !== null;
  };
  const openIt = async (on = true): Promise<void> => {
    host.open = on;
    host.fire('toggle');
    await flush();
  };
  const click = async (sel: string): Promise<void> => {
    q(sel).click();
    await flush();
  };

  it('on Linux the panel says why and offers nothing else', async () => {
    bridge.status = { kind: 'unavailable', text: TEXT.library.linux };
    panel();
    await openIt();
    expect(q('.library-problem').text()).toBe(TEXT.library.linux);
    for (const sel of ['.save', '.refresh', '.open', '.media', '.choose-folder']) expect(shown(sel)).toBe(false);
  });

  it('with no hook folder the panel asks for one, with a way to choose it', async () => {
    bridge.status = { kind: 'unavailable', text: TEXT.library.noFolder };
    panel();
    await openIt();
    expect(q('.library-problem').text()).toBe(TEXT.library.noFolder);
    expect(shown('.choose-folder')).toBe(true);
    expect(q('.choose-folder').textContent).toBe(TEXT.library.chooseFolder);
    await click('.choose-folder');
    expect(prefs).toBe(1);
    expect(shown('.save')).toBe(false);
  });

  it('opening and closing the panel starts and stops the status, and the status bar shows it only while open', async () => {
    panel();
    expect(bridge.wants).toEqual([]);
    await openIt();
    expect(bridge.wants).toEqual([['panel', true]]);
    expect(q('.library-status').text()).toBe(TEXT.library.status.inStudio);
    expect(game.at(-1)).toEqual(['panel', TEXT.library.status.inStudio]);
    bridge.push(ready({ inStudio: false }), TEXT.library.status.inGame);
    expect(q('.library-status').text()).toBe(TEXT.library.status.inGame);
    expect(game.at(-1)).toEqual(['panel', TEXT.library.status.inGame]);
    await openIt(false);
    expect(bridge.wants).toEqual([['panel', true], ['panel', false]]);
    expect(game.at(-1)).toEqual(['panel', null]);
    // A status that comes while it is closed is not shown.
    const n = game.length;
    bridge.push(ready(), TEXT.library.status.inStudio);
    expect(game).toHaveLength(n);
  });

  it('the studio-only buttons say why when clicked, and send nothing', async () => {
    bridge.status = ready({ inStudio: false });
    panel();
    await openIt();
    for (const sel of ['.open', '.media']) {
      expect(q(sel).title).toBe(TEXT.library.needsStudio);
      said.length = 0;
      await click(sel);
      expect(said).toEqual([TEXT.library.needsStudio]);
    }
    expect(bridge.opens + bridge.medias).toBe(0);
  });

  it('Save to library… runs the page flow, and sends nothing itself', async () => {
    panel();
    await openIt();
    await click('.save');
    expect(saves).toBe(1);
    expect(bridge.lists).toEqual([]);
  });

  it('a double click on Refresh is one list request, and the list shows names as text with pictures', async () => {
    let release!: () => void;
    bridge.listGate = new Promise<void>((r) => (release = r));
    panel();
    await openIt();
    q('.refresh').click();
    q('.refresh').click();
    await flush();
    expect(bridge.lists).toEqual([false]);
    expect(q('.refresh').disabled).toBe(true);
    release();
    await flush();
    expect(q('.refresh').disabled).toBe(false);
    const rows = host.querySelectorAll('.library-design');
    expect(rows).toHaveLength(2);
    // The name is text, never markup.
    expect(rows[0]!.querySelector('.design-name')!.textContent).toBe('Wren <b>');
    expect(host.all().filter((e) => e.tagName === 'b')).toEqual([]);
    expect(rows[0]!.querySelector('.design-picture')!.src).toContain('data:image/png;base64,');
    expect(rows[1]!.querySelector('.design-picture')!.hidden).toBe(true);
  });

  it('a list that came with a sentence shows it, and the next press asks the server again', async () => {
    bridge.listAnswers = [view({ designs: [], text: TEXT.library.loadingStarted, nextIsRefresh: true }), view()];
    panel();
    await openIt();
    await click('.refresh');
    expect(q('.library-list-text').text()).toBe(TEXT.library.loadingStarted);
    expect(q('.refresh').textContent).toBe(TEXT.library.askAgain);
    await click('.refresh');
    expect(bridge.lists).toEqual([false, true]);
    expect(host.querySelectorAll('.library-design')).toHaveLength(2);
    expect(q('.refresh').textContent).toBe(TEXT.library.refreshButton);
  });

  it('the list Claude\'s call brought shows in the panel without a request', async () => {
    panel();
    await openIt();
    for (const fn of bridge.listedFns) fn(view());
    expect(host.querySelectorAll('.library-design')).toHaveLength(2);
    expect(bridge.lists).toEqual([]);
  });

  it('Open from library… shows what the game is doing, can be stopped, and shows the outcome as text', async () => {
    panel();
    await openIt();
    q('.open').click();
    q('.open').click();
    await flush();
    expect(bridge.opens).toBe(1);
    expect(q('.save').disabled).toBe(true);
    for (const fn of bridge.saidFns) fn(TEXT.library.pickInGame);
    expect(q('.library-working').text()).toBe(TEXT.library.pickInGame);
    await click('.cancel');
    expect(bridge.cancels).toBe(1);
    bridge.openResolve!(outcome({ kind: 'done', text: 'Wrote <i>x</i>.', lines: ['<b>one</b>'] }));
    await flush();
    expect(q('.outcome-text').text()).toBe('Wrote <i>x</i>.');
    expect(host.querySelectorAll('.outcome-line').map((l) => l.textContent)).toEqual(['<b>one</b>']);
    expect(q('.save').disabled).toBe(false);
    expect(host.all().filter((e) => e.tagName === 'i' || e.tagName === 'b')).toEqual([]);
  });

  it('Claude asks for an open: the panel opens, says so, and nothing is sent until the user presses the button', async () => {
    const p = panel();
    const answer = p.ask('open');
    await flush();
    expect(host.open).toBe(true);
    expect(q('.claude-ask').text()).toBe(TEXT.library.claudeAsks(TEXT.library.openButton));
    expect(bridge.opens).toBe(0);
    await click('.open');
    expect(bridge.opens).toBe(1);
    bridge.openResolve!(outcome({ text: 'Wrote X.' }));
    expect(await answer).toEqual(outcome({ text: 'Wrote X.' }));
    expect(shown('.claude-ask')).toBe(false);
  });

  it('Claude asks for media, and Not now is an answer: nothing was sent', async () => {
    const p = panel();
    const answer = p.ask('media');
    await flush();
    expect(q('.claude-ask').text()).toBe(TEXT.library.claudeAsks(TEXT.library.mediaButton));
    await click('.dismiss');
    expect(await answer).toBeNull();
    expect(bridge.medias).toBe(0);
  });

  it('a second ask while one waits is answered at once, saying one is waiting, which is not the user saying no', async () => {
    const p = panel();
    void p.ask('open');
    await flush();
    const second = await p.ask('media');
    expect(second).toEqual({ kind: 'refused', text: TEXT.library.askPending, lines: [] });
    expect(second).not.toBeNull();
    expect(TEXT.library.askPending).not.toBe(TEXT.library.dismissed);
    // The first ask still waits.
    expect(q('.claude-ask').text()).toBe(TEXT.library.claudeAsks(TEXT.library.openButton));
  });

  it("the user pressing the other studio button answers Claude's ask as not taken, and the press still does its own job", async () => {
    const p = panel();
    await openIt();
    const answer = p.ask('open');
    await flush();
    await click('.media');
    expect(await answer).toEqual({ kind: 'refused', text: TEXT.library.askInstead, lines: [] });
    expect(bridge.opens).toBe(0);
    expect(bridge.medias).toBe(1);
    expect(shown('.claude-ask')).toBe(false);
    bridge.mediaResolve!(outcome({ text: 'Written.' }));
    await flush();
    expect(q('.outcome-text').text()).toBe('Written.');
  });

  it("Refresh and Save to library leave Claude's ask waiting", async () => {
    const p = panel();
    await openIt();
    let settled = false;
    void p.ask('open').then(() => (settled = true));
    await flush();
    await click('.refresh');
    await flush();
    expect(settled).toBe(false);
    expect(shown('.claude-ask')).toBe(true);
  });
});

// ------------------------------------------------------------------ with the real service behind it

describe('the chain from the dialog to the library service', () => {
  const T1 = 1 as TabId;
  const T2 = 2 as TabId;
  let dom: ReturnType<typeof installFakeDom>;
  let root: string;
  let clock: FakeClock;
  let hook: FakeHook;
  let service: LibraryService;
  let saids: Map<TabId, Set<(t: string) => void>>;
  const onWindows = process.platform === 'win32';
  const hostReady = { ready: true, build: { label: '2.0.9.1', md5: 'e101e5507cedcdeba8b73f8fd502c2ca', known: true }, runMode: 2, inGame: true, inDesigner: false, busy: false };

  beforeEach(() => {
    dom = installFakeDom();
    root = mkdtempSync(join(tmpdir(), 'library-chain-'));
    mkdirSync(join(root, 'ships'));
    writeFileSync(join(root, 'ships', 'Runner.SoH'), 'the design');
    writeFileSync(join(root, 'ships', 'Runner.final.SoH'), 'the final copy');
    clock = new FakeClock();
    hook = new FakeHook(join(root, 'hook'), { status: () => hostReady });
    saids = new Map();
    service = new LibraryService({
      platform: 'win32',
      settings: { read: () => ({ ...DEFAULT_SETTINGS, libraryHookDir: join(root, 'hook') }) },
      every: clock.every,
      now: () => clock.now,
      thumbDir: join(root, 'userData'),
      pathOf: () => join(root, 'ships', 'Runner.SoH'),
      dirty: () => false,
      finalCopy: async () => ({ path: join(root, 'ships', 'Runner.final.SoH'), final: hashBytes(readFileSync(join(root, 'ships', 'Runner.final.SoH'))), source: 'a'.repeat(64) }),
      thumbnail: async () => ({ png: PNG, seq: 1, camera: { eye: [60, -80, 40], target: [0, 0, 0], up: [0, 0, 1], fovDeg: 40, orthoHeight: null }, source: 'a'.repeat(64) }),
      pickExport: async () => null,
      openTab: () => undefined,
      statusChanged: () => undefined,
      said: (tab, text) => {
        for (const fn of saids.get(tab) ?? []) fn(text);
      },
      ...(onWindows ? {} : { toPath: (p: string) => p }),
    });
  });
  afterEach(() => {
    service.quit();
    dom.restore();
    rmSync(root, { recursive: true, force: true });
  });

  /** A dialog for a tab, its bridge the real service for that tab; the design is clean and has a final copy on record. */
  function dialogFor(tab: TabId) {
    const parent = new FakeEl('section');
    const final = join(root, 'ships', 'Runner.final.SoH').replaceAll('\\', '/');
    const quiet = { onChange: () => () => undefined, onChecks: () => () => undefined, checks: { result: null, updating: false, failed: null }, finalizePlan: async () => ({ ok: false as const, refused: '' }), finalizeStop: () => undefined, edit: async () => null, companion: api.EMPTY_COMPANION };
    const session: FinalizeSession = { host: quiet as never, path: join(root, 'ships', 'Runner.SoH'), name: 'Runner', dirty: false, save: async () => true, onState: () => () => undefined };
    const bridge: FinalizeBridge = {
      ask: async () => 0,
      writeFinalCopy: async () => ({ ok: true, path: final }),
      finalCopyOf: async () => final,
      libraryStatus: async () => ({ status: service.poller.status, text: '' }),
      libraryWant: (what, on) => service.want(tab, what, on),
      onLibraryStatus: () => () => undefined,
      onLibrarySaid: (fn) => {
        const set = saids.get(tab) ?? new Set();
        saids.set(tab, set);
        set.add(fn);
        return () => void set.delete(fn);
      },
      libraryPreview: async () => service.preview(tab),
      libraryFolder: async () => ({ ready: true, text: null }),
      librarySave: (o) => service.save(tab, o),
      libraryCancel: async () => service.cancel(tab),
    };
    const d = mountFinalize({ parent: parent as never, session, bridge, status: () => undefined, tellView: () => undefined, showCause: () => undefined, showBox: () => undefined, openChecks: () => undefined, gameStatus: () => undefined });
    return { d, parent, press: (sel: string) => parent.querySelector(sel)!.click() };
  }

  /** The clock runs, the hook answering what it finds, for `ms`. */
  async function run(ms: number): Promise<void> {
    for (let t = 0; t < ms; t += 250) {
      hook.step();
      await clock.tick(250);
    }
  }

  it('two tabs: the second save says one is running, and the hook saw one finalize', async () => {
    hook.script.finalize = () => 'take';
    const a = dialogFor(T1);
    const b = dialogFor(T2);
    void a.d.openFinalize({ thenLibrary: true });
    void b.d.openFinalize({ thenLibrary: true });
    await flush();
    a.press('.send');
    await run(1500);
    expect(hook.seen.filter((s) => s.op === 'finalize')).toHaveLength(1);
    b.press('.send');
    await run(1500);
    expect(b.parent.querySelector('.outcome-text')!.text()).toContain(TEXT.library.oneAtATime);
    expect(hook.seen.filter((s) => s.op === 'finalize')).toHaveLength(1);
    // The first is still waiting, and Stop waiting ends it by the service's own words.
    a.press('.stop-waiting');
    await run(500);
    expect(a.parent.querySelector('.outcome-text')!.text()).toContain(TEXT.library.stillWithGame);
    await a.d.close();
    await b.d.close();
  });

  it('with no game running, Save sends nothing and names the file', async () => {
    hook.script.status = () => 'leave';
    const a = dialogFor(T1);
    void a.d.openFinalize({ thenLibrary: true });
    await flush();
    a.press('.send');
    await run(8_000);
    expect(hook.seen).toEqual([]);
    // Only the status request was ever written; the save was refused before a request was.
    const ops = hook.waiting().map((n) => (JSON.parse(readFileSync(join(root, 'hook', 'requests', n), 'utf8')) as { op: string }).op);
    expect(ops.filter((o) => o !== 'status')).toEqual([]);
    const text = a.parent.querySelector('.outcome-text')!.text();
    expect(text).toContain(TEXT.library.notRunning);
    expect(text).toContain('Runner.final.SoH');
    await a.d.close();
  });
});
