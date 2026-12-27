// SPDX-License-Identifier: MIT
import { RecoveryTrust } from '../src/main/recovery-trust';
import { readdirSync } from 'node:fs';
import { rgbaPng } from '../src/main/texture-files';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { FileGuard, type Watcher } from '../src/main/file-guard';
import { createHandlers, pageReadyOf, type HandlerDeps, type Handlers } from '../src/main/ipc-handlers';
import { RecoveryKeeper, standInsFor } from '../src/main/recovery';
import { tabPageLost, type PageLostDeps } from '../src/main/page-lost';
import { SettingsStore } from '../src/main/settings';
import { WindowFiles } from '../src/main/window-files';
import { windowTitle, WindowRegistry } from '../src/main/windows';
import { asTab, asWin, TabModel, type TabId, type WinId } from '../src/main/tabs';
import { CHANNELS, type OpenResult, type Settings } from '../src/shared/ipc';
import { TEXT } from '../src/shared/text';
import type { MenuItemConstructorOptions } from 'electron';
import { menuTemplate } from '../src/main/menu';
import { addEntryAvailable } from '../src/shared/add-menu';
import { NO_PROPS } from '../src/shared/prop-menu';
import { MAX_IMAGE_BYTES } from '../src/main/model-files';
import { KEYMAP } from '../src/shared/keys';
import type { ModelMenuState } from '../src/shared/model-menus';
import { renamer } from './helpers/save-text';
import { textBehind } from './helpers/inside';

const NO_COMPANION = { text: null, overExisting: '{}', unreadable: false };
const bytes = (s: string): Uint8Array => new TextEncoder().encode(s);
/** `s` after a PNG's first eight bytes: what main takes as a picture to keep. */
const pngOf = (s: string): Uint8Array => Uint8Array.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, ...bytes(s)]);
const noWatch: Watcher = () => () => undefined;

/**
 * What the page tells main after it tried to load an opened file: `opened(token, accepted)`. Called through a cast and
 * only if present, so these tests ran (and failed on their assertions) before main had it.
 */
function settle(h: Handlers, id: number, r: OpenResult | null, accepted: boolean): void {
  const opened = (h as unknown as { opened?: (id: number, token: unknown, accepted: unknown) => void }).opened;
  if (r?.ok) opened?.(id, (r as { token?: unknown }).token, accepted);
}

/** Makes a link at `link` to `target`: a file link, or where Windows refuses those without rights, a junction to the
 * target's folder. Returns the path that reaches `target` through the link, or null if neither can be made. */
function linkTo(target: string, base: string): string | null {
  const link = join(base, 'link.SoH');
  try {
    symlinkSync(target, link, 'file');
    return link;
  } catch {
    // Windows without Developer Mode refuses file links; a junction needs no rights.
  }
  try {
    const j = join(base, 'junction');
    symlinkSync(join(target, '..'), j, 'junction');
    return join(j, 'A.SoH');
  } catch {
    return null;
  }
}

describe('window registry', () => {
  let base: string;
  beforeEach(() => {
    base = mkdtempSync(join(tmpdir(), 'drydock-windows-'));
    mkdirSync(join(base, 'ships'));
    writeFileSync(join(base, 'ships', 'A.SoH'), 'a');
  });
  afterEach(() => rmSync(base, { recursive: true, force: true }));

  it('a file open in one tab is found by another spelling', (ctx) => {
    const file = join(base, 'ships', 'A.SoH');
    const win = new WindowRegistry('win32');
    win.add(asTab(1), file);
    win.add(asTab(2), null);
    expect(win.findByPath(file)).toBe(1);
    expect(win.findByPath(join(base, 'SHIPS', 'a.soh'))).toBe(1);
    expect(win.findByPath(join(base, 'ships', '..', 'ships', 'A.SoH'))).toBe(1);
    expect(win.findByPath(join(base, 'ships', 'B.SoH'))).toBeNull();
    // On Linux the case matters.
    const linux = new WindowRegistry('linux');
    linux.add(asTab(1), file);
    if (process.platform === 'linux') expect(linux.findByPath(join(base, 'SHIPS', 'a.soh'))).toBeNull();
    // A moved or closed tab is no longer found there.
    win.setPath(asTab(1), join(base, 'ships', 'C.SoH'));
    expect(win.findByPath(file)).toBeNull();
    win.setPath(asTab(2), file);
    expect(win.findByPath(file)).toBe(2);
    win.remove(asTab(2));
    expect(win.findByPath(file)).toBeNull();

    const link = linkTo(file, base);
    if (link === null) {
      console.warn('this system refused to make a link, so the link case was not checked');
      ctx.skip();
      return;
    }
    const reg = new WindowRegistry();
    reg.add(asTab(7), file);
    expect(reg.findByPath(link)).toBe(7);
    reg.setPath(asTab(7), link);
    expect(reg.findByPath(file)).toBe(7);
  });

  it('the window title names the design and marks unsaved changes', () => {
    expect(windowTitle('Ship.SoH', false)).toBe(`Ship.SoH — ${TEXT.app.name}`);
    expect(windowTitle('Ship.SoH', true)).toBe(`Ship.SoH • — ${TEXT.app.name}`);
  });
});

describe('handlers', () => {
  let base: string;
  let project: string;
  let outside: string;
  let picks: (string | null)[];
  let saveTargets: (string | null)[];
  let saveDefaults: string[];
  let answers: number[];
  let asked: { message: string; buttons: string[] }[];
  let created: { file: string | null; from: number | null }[];
  /** The tabs main was asked to open: in which window, with which file. */
  let openedTabs: { win: number; file: string | null }[];
  let focused: number[];
  let closed: number[];
  let titles: Map<number, string>;
  /** Main's tab model, which the handlers read; the tests change it as main does. */
  let tabs: TabModel;
  let sent: { id: number; channel: string; payload: unknown }[];
  let settings: SettingsStore;
  let deps: HandlerDeps;
  let nextId: number;

  beforeEach(() => {
    base = mkdtempSync(join(tmpdir(), 'drydock-handlers-'));
    project = join(base, 'project');
    outside = join(base, 'elsewhere');
    mkdirSync(project);
    mkdirSync(outside);
    writeFileSync(join(project, 'In.SoH'), 'in');
    writeFileSync(join(outside, 'Out.SoH'), 'out');
    picks = [];
    saveTargets = [];
    saveDefaults = [];
    answers = [];
    asked = [];
    created = [];
    openedTabs = [];
    focused = [];
    closed = [];
    titles = new Map();
    sent = [];
    nextId = 10;
    tabs = new TabModel();
    settings = new SettingsStore(join(base, 'settings'));
    settings.update({ lastProject: project });
    deps = {
      settings,
      registry: new WindowRegistry(),
      tabs,
      platform: process.platform,
      documentsDir: () => base,
      newGuard: () => new FileGuard({ watch: noWatch }),
      dialogs: {
        open: async () => picks.shift() ?? null,
        openFolder: async () => picks.shift() ?? null,
        saveAs: async (_id, defaultPath) => {
          saveDefaults.push(defaultPath);
          return saveTargets.shift() ?? null;
        },
        ask: async (_id, q) => {
          asked.push(q);
          return answers.shift() ?? q.cancelId;
        },
      },
      windows: {
        create: (o) => {
          created.push(o);
          return asWin(nextId++);
        },
        openTab: (win, file) => {
          openedTabs.push({ win, file });
          return asTab(nextId++);
        },
        focusTab: (id) => focused.push(id),
        closeTab: (id) => closed.push(id),
        setTitle: (id, t) => titles.set(id, t),
        send: (id, channel, payload) => sent.push({ id, channel, payload }),
      },
    };
  });
  afterEach(() => rmSync(base, { recursive: true, force: true }));

  /**
   * A window with one tab, both numbered `n`, as main makes them until the strip: the model first, then the handlers'
   * window part and tab part. `from` is the opener's tab.
   */
  function addOne(h: Handlers, n: number, file: string | null = null, from: number | null = null): void {
    tabs.addWindow(asWin(n));
    tabs.addTab(asWin(n), asTab(n));
    h.addWindow(asWin(n), { from: from === null ? null : asTab(from) });
    h.addTab(asTab(n), asWin(n), file);
  }
  /**
   * The token of the save request main sent tab `tab`'s page (CHANNELS.saveRequest), once it has; a later one than
   * `after` when given.
   */
  async function saveRequested(tab: number, after?: number): Promise<number> {
    for (let i = 0; i < 100; i++) {
      const m = sent.filter((x) => x.id === tab && x.channel === CHANNELS.saveRequest).at(-1);
      if (m && typeof m.payload === 'number' && m.payload !== after) return m.payload;
      await new Promise((r) => setTimeout(r, 0));
    }
    throw new Error(`main never asked tab ${tab}'s page to save`);
  }
  /** Closes addOne's window as main does: the tab first, then the window. */
  function dropOne(h: Handlers, n: number): void {
    h.removeTab(asTab(n));
    tabs.removeTab(asTab(n));
    h.removeWindow(asWin(n));
    tabs.removeWindow(asWin(n));
  }

  describe('a window part and a tab part', () => {
    /** Window `win`, made as main makes it: the model first, then the handlers' window part. `from` is the opener's tab. */
    function addWin(h: Handlers, win: number, from: number | null = null): void {
      tabs.addWindow(asWin(win));
      h.addWindow(asWin(win), { from: from === null ? null : asTab(from) });
    }
    /** Tab `tab` at the end of window `win`'s strip (it becomes the active tab), then the handlers' tab part. */
    function addTabTo(h: Handlers, tab: number, win: number, file: string | null = null): void {
      tabs.addTab(asWin(win), asTab(tab));
      h.addTab(asTab(tab), asWin(win), file);
    }

    it("a tab takes its window's project, and Open Folder from one tab changes it for every tab in that window", async () => {
      const h = createHandlers(deps);
      addWin(h, 1);
      addTabTo(h, 10, 1);
      addTabTo(h, 11, 1);
      addWin(h, 2);
      addTabTo(h, 20, 2);
      expect(h.projectOf(asWin(1))).toBe(project);
      expect(h.grantsOf(asTab(11)).project).toBe(project);
      picks.push(outside);
      await h.openFolderDialog(asTab(10));
      expect(h.projectOf(asWin(1))).toBe(outside);
      expect(h.grantsOf(asTab(10)).project).toBe(outside);
      expect(h.grantsOf(asTab(11)).project).toBe(outside);
      // The other tab may read from the new project too, and the other window keeps its own.
      expect(await h.grantsOf(asTab(11)).mayRead(join(outside, 'Out.SoH'))).toBe(true);
      expect(h.projectOf(asWin(2))).toBe(project);
      expect(h.grantsOf(asTab(20)).project).toBe(project);
      // A tab added later takes its window's project as it is now.
      addTabTo(h, 12, 1);
      expect(h.grantsOf(asTab(12)).project).toBe(outside);
    });

    it("Open Folder tells every tab's file rule of its window, and no other", async () => {
      const told: [number, string | null][] = [];
      deps.windowFiles = (id) => ({ setProject: (root: string | null) => void told.push([id, root]), allow: () => undefined }) as unknown as WindowFiles;
      const h = createHandlers(deps);
      addWin(h, 1);
      addTabTo(h, 10, 1);
      addTabTo(h, 11, 1);
      addWin(h, 2);
      addTabTo(h, 20, 2);
      told.length = 0;
      picks.push(outside);
      await h.openFolderDialog(asTab(11));
      expect(told.sort()).toEqual([[10, outside], [11, outside]]);
    });

    it("a window opened from a tab takes that tab's window's project", async () => {
      const h = createHandlers(deps);
      addWin(h, 1);
      addTabTo(h, 10, 1);
      picks.push(outside);
      await h.openFolderDialog(asTab(10));
      settings.update({ lastProject: project });
      addWin(h, 2, 10);
      expect(h.projectOf(asWin(2))).toBe(h.projectOf(asWin(1)));
      expect(h.projectOf(asWin(2))).toBe(outside);
      addWin(h, 3);
      expect(h.projectOf(asWin(3))).toBe(project);
    });

    it("the dialogs get the tab's window", async () => {
      const wins: number[] = [];
      deps.dialogs.open = async (win) => (wins.push(win as number), null);
      const h = createHandlers(deps);
      addWin(h, 1);
      addTabTo(h, 10, 1);
      addTabTo(h, 11, 1);
      expect(await h.openDialog(asTab(11))).toMatchObject({ ok: false, cancelled: true });
      expect(wins).toEqual([1]);
      // A cancelled Open makes no tab.
      expect(openedTabs).toEqual([]);
    });

    it('the title follows the active tab only', () => {
      const h = createHandlers(deps);
      addWin(h, 1);
      addTabTo(h, 10, 1);
      addTabTo(h, 11, 1);
      const doc = (name: string) => ({ path: null, name, dirty: false, undoLabel: null, redoLabel: null });
      tabs.activate(asTab(10));
      h.setDocumentState(asTab(10), doc('A.SoH'));
      expect(titles.get(1)).toBe(windowTitle('A.SoH', false));
      tabs.activate(asTab(11));
      h.setDocumentState(asTab(10), doc('A2.SoH'));
      expect(titles.get(1)).toBe(windowTitle('A.SoH', false));
      expect(h.documentOf(asTab(10))?.name).toBe('A2.SoH');
      h.setDocumentState(asTab(11), doc('B.SoH'));
      expect(titles.get(1)).toBe(windowTitle('B.SoH', false));
    });

    it('a file open in one tab is found by path from another tab of another window, and focusTab names that tab', async () => {
      const h = createHandlers(deps);
      addWin(h, 1);
      const inside = join(project, 'In.SoH');
      addTabTo(h, 10, 1, inside);
      addTabTo(h, 11, 1);
      addWin(h, 2);
      addTabTo(h, 20, 2);
      settle(h, 10, await h.initialFile(asTab(10)), true);
      expect(await h.openPath(asTab(20), inside)).toEqual({ ok: false, cancelled: true, elsewhere: true });
      expect(focused).toEqual([10]);
    });

    describe('opening into tabs', () => {
      const blank = { path: null, name: 'Untitled', dirty: false, undoLabel: null, redoLabel: null };
      const elsewhere = { ok: false, cancelled: true, elsewhere: true };

      it('the project list opens into a new tab, from an untitled untouched tab too, and leaves that tab as it was', async () => {
        const h = createHandlers(deps);
        addWin(h, 1);
        addTabTo(h, 10, 1);
        h.setDocumentState(asTab(10), blank);
        const inside = join(project, 'In.SoH');
        expect(await h.openPath(asTab(10), inside)).toEqual(elsewhere);
        expect(openedTabs).toEqual([{ win: 1, file: inside }]);
        // Nothing was read for tab 10: it holds nothing and claims nothing.
        expect(deps.registry.pathOf(asTab(10))).toBeNull();
        // An edited tab the same.
        h.setDocumentState(asTab(10), { ...blank, dirty: true });
        const two = join(project, 'Two.SoH');
        writeFileSync(two, 'two');
        expect(await h.openPath(asTab(10), two)).toEqual(elsewhere);
        expect(openedTabs.at(-1)).toEqual({ win: 1, file: two });
      });

      it('File › Open from an untitled untouched tab opens the file in a new tab and leaves the untitled tab', async () => {
        const h = createHandlers(deps);
        addWin(h, 1);
        addTabTo(h, 10, 1);
        h.setDocumentState(asTab(10), blank);
        picks.push(join(outside, 'Out.SoH'));
        expect(await h.openDialog(asTab(10))).toEqual(elsewhere);
        expect(openedTabs).toEqual([{ win: 1, file: join(outside, 'Out.SoH') }]);
        expect(deps.registry.pathOf(asTab(10))).toBeNull();
        expect(h.documentOf(asTab(10))).toEqual(blank);
      });

      it("opening a file another window's hidden tab has shows that tab and brings its window forward", async () => {
        const h = createHandlers(deps);
        addWin(h, 1);
        addTabTo(h, 10, 1);
        addWin(h, 2);
        const inside = join(project, 'In.SoH');
        addTabTo(h, 20, 2, inside);
        addTabTo(h, 21, 2); // 20 is hidden now
        settle(h, 20, await h.initialFile(asTab(20)), true);
        h.setDocumentState(asTab(10), blank);
        expect(await h.openPath(asTab(10), inside)).toEqual(elsewhere);
        expect(focused).toEqual([20]);
        expect(openedTabs).toEqual([]);
        // Nothing was read for tab 10: it holds nothing and claims nothing.
        expect(deps.registry.pathOf(asTab(10))).toBeNull();
        expect(deps.registry.findByPath(inside)).toBe(20);
      });

      it('a tab opening its own file again reads it there, edited or not: the page asks', async () => {
        const h = createHandlers(deps);
        addWin(h, 1);
        const inside = join(project, 'In.SoH');
        addTabTo(h, 10, 1, inside);
        settle(h, 10, await h.initialFile(asTab(10)), true);
        h.setDocumentState(asTab(10), { ...blank, path: inside, name: 'In', dirty: true });
        expect(await h.openPath(asTab(10), inside)).toMatchObject({ ok: true, path: inside });
        expect(openedTabs).toEqual([]);
        expect(focused).toEqual([]);
      });

      it('Save As onto a path another tab has is refused as before', async () => {
        const h = createHandlers(deps);
        addWin(h, 1);
        const inside = join(project, 'In.SoH');
        addTabTo(h, 10, 1, inside);
        addTabTo(h, 11, 1);
        settle(h, 10, await h.initialFile(asTab(10)), true);
        saveTargets.push(inside);
        expect(await h.saveAsDialog(asTab(11), 'In.SoH', bytes('x'), NO_COMPANION)).toEqual({ ok: false, cancelled: false, message: TEXT.files.openElsewhere(inside) });
        expect(readFileSync(inside, 'utf8')).toBe('in');
      });

      it("Open Folder from one tab tells the window's other tabs, not other windows", async () => {
        const h = createHandlers(deps);
        addWin(h, 1);
        addTabTo(h, 10, 1);
        addTabTo(h, 11, 1);
        addWin(h, 2);
        addTabTo(h, 20, 2);
        picks.push(outside);
        await h.openFolderDialog(asTab(10));
        const told = sent.filter((m) => m.channel === CHANNELS.projectChanged).map((m) => m.id);
        expect(told).toEqual([11]);
      });

      it('File › New on an untitled untouched tab opens a second tab', () => {
        const h = createHandlers(deps);
        addWin(h, 1);
        addTabTo(h, 10, 1);
        h.setDocumentState(asTab(10), blank);
        expect(h.runAction(asTab(10), 'file.new')).toBe(true);
        expect(openedTabs).toEqual([{ win: 1, file: null }]);
        expect(sent.filter((m) => m.channel === CHANNELS.status)).toEqual([]);
        // And again from an edited tab.
        h.setDocumentState(asTab(10), { ...blank, dirty: true });
        h.runAction(asTab(10), 'file.new');
        expect(openedTabs).toEqual([{ win: 1, file: null }, { win: 1, file: null }]);
      });

      it("a page's word that it started is checked: a path or none, and a few short lines", () => {
        expect(pageReadyOf({ path: null, said: [] })).toEqual({ path: null, said: [] });
        expect(pageReadyOf({ path: 'C:/a.SoH', said: ['x'], extra: 1 })).toEqual({ path: 'C:/a.SoH', said: ['x'] });
        expect(pageReadyOf({ path: 3, said: [] })).toBeNull();
        expect(pageReadyOf({ path: null, said: [1] })).toBeNull();
        expect(pageReadyOf(null)).toBeNull();
        const long = pageReadyOf({ path: null, said: Array.from({ length: 30 }, () => 'y'.repeat(5000)) })!;
        expect(long.said).toHaveLength(20);
        expect(long.said[0]).toHaveLength(2000);
      });

    });

    it('tab ids and window ids that overlap reach the right one', async () => {
      const askedOf: number[] = [];
      deps.dialogs.open = async (win) => (askedOf.push(win as number), null);
      deps.dialogs.ask = async (win, q) => (askedOf.push(win), q.cancelId);
      const h = createHandlers(deps);
      // Window 1 holds tabs 2 and 3 (3 active); window 2 holds tab 1.
      addWin(h, 1);
      addTabTo(h, 2, 1);
      addTabTo(h, 3, 1);
      addWin(h, 2);
      addTabTo(h, 1, 2);
      h.setDocumentState(asTab(1), { path: null, name: 'One.SoH', dirty: false, undoLabel: null, redoLabel: null });
      expect([...titles.keys()]).toEqual([2]);
      await h.openDialog(asTab(2));
      await h.ask(asTab(1), { message: 'm', buttons: ['ok'], cancelId: 0 });
      expect(askedOf).toEqual([1, 2]);
      await h.setUnits('ft');
      expect(sent.filter((m) => m.channel === CHANNELS.settings).map((m) => m.id).sort()).toEqual([1, 2, 3]);
      expect(h.hasTab(asTab(3))).toBe(true);
      expect(h.hasWin(asWin(3))).toBe(false);
      expect(h.hasWin(asWin(2))).toBe(true);
    });
  });

  it('a picked or saved-as path is allowed for that window only', async () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    addOne(h, 2);
    const out = join(outside, 'Out.SoH');
    expect(await h.grantsOf(asTab(1)).mayRead(out)).toBe(false);
    picks.push(out);
    // The pick opens in a new tab of window 1 (tab 3, as main makes it), which reads it as its start file.
    expect(await h.openDialog(asTab(1))).toEqual({ ok: false, cancelled: true, elsewhere: true });
    expect(openedTabs).toEqual([{ win: 1, file: out }]);
    tabs.addTab(asWin(1), asTab(3));
    h.addTab(asTab(3), asWin(1), out);
    const opened = await h.initialFile(asTab(3));
    expect(opened).toMatchObject({ ok: true, path: out });
    settle(h, 3, opened, true);
    expect(await h.grantsOf(asTab(3)).mayRead(out)).toBe(true);
    expect(await h.grantsOf(asTab(3)).mayWrite(out)).toBe(true);
    expect(await h.grantsOf(asTab(2)).mayRead(out)).toBe(false);
    expect(await h.grantsOf(asTab(2)).mayWrite(out)).toBe(false);
    // The tab whose dialog picked it isn't granted it: only the tab that opened it is.
    expect(await h.grantsOf(asTab(1)).mayRead(out)).toBe(false);
    expect(await h.grantsOf(asTab(1)).mayWrite(out)).toBe(false);

    // Save As outside the project, then a plain save there: allowed in that window, refused in the other.
    const target = join(outside, 'New.SoH');
    saveTargets.push(target);
    expect(await h.saveAsDialog(asTab(2), 'New.SoH', bytes('one'), NO_COMPANION)).toEqual({ ok: true, path: target, notes: [] });
    expect(saveDefaults).toEqual([join(project, 'New.SoH')]);
    expect(await h.write(asTab(2), target, bytes('two'), false, NO_COMPANION)).toEqual({ ok: true, path: target, notes: [] });
    expect(readFileSync(target, 'utf8')).toBe('two');
    expect(await h.grantsOf(asTab(1)).mayWrite(target)).toBe(false);
    const refused = await h.write(asTab(1), target, bytes('three'), true, NO_COMPANION);
    expect(refused).toMatchObject({ ok: false, cancelled: false });
    expect(readFileSync(target, 'utf8')).toBe('two');
  });

  it('Save and Save As never write a design under a .final.SoH name', async () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    for (const name of ['Runner.final.SoH', 'Runner.FINAL.soh']) {
      const target = join(outside, name);
      saveTargets.push(target);
      expect(await h.saveAsDialog(asTab(1), name, bytes('d'), NO_COMPANION)).toEqual({ ok: false, cancelled: false, message: TEXT.finalize.notForSave(name) });
      expect(await h.write(asTab(1), target, bytes('d'), true, NO_COMPANION)).toEqual({ ok: false, cancelled: false, message: TEXT.finalize.notForSave(name) });
      expect(existsSync(target)).toBe(false);
    }
  });

  it("a dialog raised for a hidden tab (Claude's save_design on an untitled tab, a page question) shows that tab first", async () => {
    const order: string[] = [];
    deps.windows.show = (tab) => {
      order.push(`show ${tab}`);
      tabs.activate(tab);
    };
    const saveAs = deps.dialogs.saveAs;
    deps.dialogs.saveAs = (win, p) => (order.push(`saveAs ${win}`), saveAs(win, p));
    const ask = deps.dialogs.ask;
    deps.dialogs.ask = (win, q) => (order.push(`ask ${win}`), ask(win, q));
    const h = createHandlers(deps);
    addOne(h, 1);
    // A second tab in window 1, shown: tab 1 is hidden.
    tabs.addTab(asWin(1), asTab(2));
    h.addTab(asTab(2), asWin(1), null);
    tabs.activate(asTab(2));
    await h.saveAsDialog(asTab(1), 'New.SoH', bytes('one'), NO_COMPANION);
    expect(order).toEqual(['show 1', 'saveAs 1']);
    // The shown tab's own dialogs show nothing first.
    order.length = 0;
    await h.ask(asTab(1), { message: 'm', buttons: ['OK'], cancelId: 0 });
    expect(order).toEqual(['ask 1']);
    tabs.activate(asTab(2));
    order.length = 0;
    await h.ask(asTab(1), { message: 'm', buttons: ['OK'], cancelId: 0 });
    expect(order).toEqual(['show 1', 'ask 1']);
  });

  it('an older design opens with the companion beside it, and a save takes it into the file', async () => {
    const h = createHandlers(deps);
    const inside = join(project, 'In.SoH');
    addOne(h, 1, inside);
    writeFileSync(inside, 'design');
    writeFileSync(join(project, 'In.drydock.json'), '{"was":1}');
    const opened = await h.initialFile(asTab(1));
    expect(opened).toMatchObject({ ok: true, companionText: '{"was":1}' });
    settle(h, 1, opened, true);
    const r = await h.write(asTab(1), inside, bytes('v2'), true, { text: '{"now":2}', overExisting: '{}', unreadable: false });
    expect(r).toEqual({ ok: true, path: inside, notes: [TEXT.companion.takenIn('In.drydock.json', 'In.drydock.json.old')] });
    expect(readFileSync(inside, 'utf8').startsWith('v2DRYDOCK')).toBe(true);
    expect(readFileSync(join(project, 'In.drydock.json.old'), 'utf8')).toBe('{"was":1}');
    // A file this window never read the companion of is renamed, with a note.
    const other = join(project, 'Other.SoH');
    writeFileSync(join(project, 'Other.drydock.json'), 'x');
    expect(await h.write(asTab(1), other, bytes('o'), true, NO_COMPANION)).toMatchObject({ ok: true, notes: [TEXT.companion.othersRenamed('Other.drydock.json', 'Other.drydock.json.old')] });
  });

  it('View › Save View as Image asks where, writes a .png there, and never writes over a file the save window did not ask about', async () => {
    const png = (t: string): Uint8Array => new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, ...Buffer.from(t)]);
    const asks: string[] = [];
    const targets: (string | null)[] = [];
    deps.dialogs.saveImage = async (_id, at) => {
      asks.push(at);
      return targets.shift() ?? null;
    };
    const h = createHandlers(deps);
    addOne(h, 1);
    // A name that isn't .png, and bytes that aren't bytes, are refused before any dialog.
    expect(await h.saveImage(asTab(1), 'Ship.glb', bytes('x'))).toEqual({ ok: false, reason: TEXT.viewImage.notPng });
    expect(await h.saveImage(asTab(1), 'Ship.png', 'x')).toEqual({ ok: false, reason: TEXT.viewImage.notPng });
    // Bytes that aren't a PNG (no signature), and a PNG over the cap, are refused before any dialog and write.
    expect(await h.saveImage(asTab(1), 'Ship.png', bytes('not a png at all'))).toEqual({ ok: false, reason: TEXT.viewImage.notPng });
    const sig = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    const big = new Uint8Array(MAX_IMAGE_BYTES + 1);
    big.set(sig);
    expect(await h.saveImage(asTab(1), 'Ship.png', big)).toEqual({ ok: false, reason: TEXT.viewImage.notPng });
    expect(asks).toEqual([]);
    expect(await h.saveImage(asTab(1), 'Ship.png', png('x'))).toEqual({ ok: false, reason: 'cancelled' });
    expect(asks).toEqual([join(project, 'Ship.png')]);
    const target = join(outside, 'View.png');
    targets.push(target);
    expect(await h.saveImage(asTab(1), '../a/Sh:ip.png', png('PNG'))).toEqual({ ok: true, name: 'View.png' });
    expect(readFileSync(target).subarray(8).toString()).toBe('PNG');
    // A name given back without the ending gets it; a file already there is never written over.
    targets.push(join(outside, 'Bare'), join(outside, 'Bare'));
    expect(await h.saveImage(asTab(1), 'Ship.png', png('a'))).toEqual({ ok: true, name: 'Bare.png' });
    expect(await h.saveImage(asTab(1), 'Ship.png', png('b'))).toEqual({ ok: false, reason: TEXT.viewImage.exists('Bare.png') });
    expect(readFileSync(join(outside, 'Bare.png')).subarray(8).toString()).toBe('a');
    // A model's ending is not the image's.
    targets.push(join(outside, 'Hull.obj'));
    expect(await h.saveImage(asTab(1), 'Ship.png', png('o'))).toEqual({ ok: false, reason: TEXT.viewImage.notPng });
    expect(existsSync(join(outside, 'Hull.obj'))).toBe(false);
  });

  it('File › Export… asks where in the project folder, writes there, and answers only the file name', async () => {
    const asks: { at: string; format: string }[] = [];
    const targets: (string | null)[] = [];
    deps.dialogs.saveExport = async (_id, at, format) => {
      asks.push({ at, format });
      return targets.shift() ?? null;
    };
    const h = createHandlers(deps);
    addOne(h, 1);
    // A name that isn't .obj or .glb, and bytes that aren't bytes, are refused before any dialog.
    expect(await h.saveExport(asTab(1), 'Ship.stl', bytes('x'))).toEqual({ ok: false, reason: TEXT.exporter.notModel });
    expect(await h.saveExport(asTab(1), 'Ship.glb', 'x')).toEqual({ ok: false, reason: TEXT.exporter.notModel });
    expect(asks).toEqual([]);
    // Cancelled: nothing written.
    expect(await h.saveExport(asTab(1), 'Ship.glb', bytes('x'))).toEqual({ ok: false, reason: 'cancelled' });
    // Written where the user chose; folders and bad characters in the page's name are dropped.
    const target = join(outside, 'Hull.glb');
    targets.push(target);
    expect(await h.saveExport(asTab(1), '../a/Sh:ip.glb', bytes('glTF'))).toEqual({ ok: true, name: 'Hull.glb' });
    expect(readFileSync(target, 'utf8')).toBe('glTF');
    expect(asks.map((a) => a.format)).toEqual(['glb', 'glb']);
    expect(asks[1]!.at).toBe(join(project, 'Ship.glb'));
    // A path the dialog gave with another model's ending is refused, unwritten.
    targets.push(join(outside, 'Hull.gltf'));
    expect(await h.saveExport(asTab(1), 'Ship.obj', bytes('o'))).toEqual({ ok: false, reason: TEXT.exporter.notModel });
    expect(existsSync(join(outside, 'Hull.gltf'))).toBe(false);
    // A name the dialog gave back with no ending gets the format's.
    targets.push(join(outside, 'Bare'));
    expect(await h.saveExport(asTab(1), 'Ship.obj', bytes('o'))).toEqual({ ok: true, name: 'Bare.obj' });
    expect(readFileSync(join(outside, 'Bare.obj'), 'utf8')).toBe('o');
    // The dialog asked about "Bare", not "Bare.obj": a file there is never written over, and the user is told to pick it.
    targets.push(join(outside, 'Bare'));
    expect(await h.saveExport(asTab(1), 'Ship.obj', bytes('new'))).toEqual({ ok: false, reason: TEXT.exporter.exists('Bare.obj') });
    expect(readFileSync(join(outside, 'Bare.obj'), 'utf8')).toBe('o');
    // A trailing dot, or an ending that is no model's, gets the format's; another model ending is refused.
    targets.push(join(outside, 'Dot.'), join(outside, 'Ship.v2'), join(outside, 'Hull.stl'));
    expect(await h.saveExport(asTab(1), 'Ship.glb', bytes('d'))).toEqual({ ok: true, name: 'Dot.glb' });
    expect(await h.saveExport(asTab(1), 'Ship.glb', bytes('v'))).toEqual({ ok: true, name: 'Ship.v2.glb' });
    expect(await h.saveExport(asTab(1), 'Ship.glb', bytes('s'))).toEqual({ ok: false, reason: TEXT.exporter.notModel });
    expect(existsSync(join(outside, 'Hull.stl'))).toBe(false);
  });

  describe('recovery copies through main', () => {
    let keepers: Map<number, RecoveryKeeper>;
    let snapSeq: number;
    let snapHang: boolean;
    let snapGate: Promise<void> | null;
    let told: string[];
    let claims: Set<string>;
    const recoveryDir = (): string => join(base, 'settings', 'recovery');
    const inside = (): string => join(project, 'In.SoH');
    const copyOf = (): string => join(project, 'In.recovery.SoH');
    beforeEach(() => {
      keepers = new Map();
      snapSeq = 1;
      snapHang = false;
      snapGate = null;
      told = [];
      claims = new Set<string>();
      utimesSync(inside(), 1000, 1000); // the design was saved long ago
      deps.recoveryDir = recoveryDir();
      deps.flushWaitMs = 50;
      deps.keeper = (id) => {
        const k = new RecoveryKeeper({
          claims,
          chainWaitMs: 20,
          snapshot: async () => {
            if (snapHang) await new Promise(() => undefined);
            const gate = snapGate;
            snapGate = null;
            if (gate) await gate;
            return { bytes: bytes(`snap ${snapSeq}`), seq: snapSeq };
          },
          write: async (p, b) => {
            if (dirname(p) === recoveryDir()) mkdirSync(recoveryDir(), { recursive: true });
            writeFileSync(p, b);
          },
          remove: async (p) => rmSync(p, { force: true }),
          exists: (p) => existsSync(p),
          fallbackDir: recoveryDir(),
          say: (t) => told.push(t),
        });
        keepers.set(id, k);
        return k;
      };
    });
    const state = (h: Handlers, id: number, path: string | null, name: string, dirty: boolean, undoLabel: string | null = null): void =>
      h.setDocumentState(asTab(id), { path, name, dirty, undoLabel, redoLabel: null });

    // Surface B Task 4 round 2 (review I6): a recovery name proves nothing. Only a companion the keeper recorded writing,
    // its text unchanged, is trusted with unsaved images: opened directly, or offered as a restore.
    it("unsaved images are trusted only in a recovery companion Drydock recorded, opened or offered", async () => {
      const trust = new RecoveryTrust(join(base, 'settings', 'recovery-trust.json'), process.platform);
      deps.recoveryTrust = trust;
      const comp = `${JSON.stringify({ drydock: 1, surface: { textures: [], pins: [0, 1], repeatSize: null, unsaved: { 'textures/x.png': 'iVBORw0KGgo=' } } })}\n`;
      const companion = join(project, 'In.recovery.drydock.json');
      // A copy someone sent, named as Drydock names them: opened directly, not trusted.
      writeFileSync(copyOf(), 'copy');
      writeFileSync(companion, comp);
      const h = createHandlers(deps);
      addOne(h, 1, copyOf());
      const sent = (await h.initialFile(asTab(1)))!;
      expect(sent).toMatchObject({ ok: true, unsavedAs: 'In', companionText: comp });
      expect(sent).not.toHaveProperty('unsavedTrusted');
      // Offered with its design: not trusted either.
      const h2 = createHandlers(deps);
      addOne(h2, 2, inside());
      const offered = (await h2.initialFile(asTab(2)))!;
      expect(offered.ok && offered.recovery?.companionText).toBe(comp);
      expect(offered.ok && offered.recovery?.unsavedTrusted).toBeFalsy();
      // A design whose copy the keeper wrote (recorded): trusted opened directly and offered; a byte changed since, neither.
      const two = join(project, 'Two.SoH');
      const twoCopy = join(project, 'Two.recovery.SoH');
      const twoComp = join(project, 'Two.recovery.drydock.json');
      writeFileSync(two, 'two');
      utimesSync(two, 1000, 1000);
      writeFileSync(twoCopy, 'copy');
      writeFileSync(twoComp, comp);
      trust.record(twoComp, comp);
      const h3 = createHandlers(deps);
      addOne(h3, 3, twoCopy);
      expect(await h3.initialFile(asTab(3))).toMatchObject({ unsavedTrusted: true });
      h3.cleared(asTab(3));
      const h4 = createHandlers(deps);
      addOne(h4, 4, two);
      const o4 = (await h4.initialFile(asTab(4)))!;
      expect(o4.ok && o4.recovery?.unsavedTrusted).toBe(true);
      h4.cleared(asTab(4));
      writeFileSync(twoComp, comp.replace('x.png', 'y.png'));
      const h5 = createHandlers(deps);
      addOne(h5, 5, two);
      const o5 = (await h5.initialFile(asTab(5)))!;
      expect(o5.ok && o5.recovery?.unsavedTrusted).toBeFalsy();
      delete deps.recoveryTrust;
    });

    it("the keeper records each recovery companion it writes, and a fresh trust file reads it back", async () => {
      const file = join(base, 'settings', 'recovery-trust.json');
      const trust = new RecoveryTrust(file, 'win32');
      const k = new RecoveryKeeper({
        claims: new Set(), snapshot: async () => ({ bytes: bytes('s'), seq: 1, companionText: '{"drydock":1}\n' }),
        write: async (p, b) => writeFileSync(p, b), remove: async (p) => rmSync(p, { force: true }), exists: (p) => existsSync(p),
        fallbackDir: recoveryDir(), say: () => undefined, trust,
      });
      k.state({ path: join(project, 'Trusty.SoH'), name: 'Trusty', dirty: true }, project);
      await k.tick();
      await k.settled();
      // Where the keeper put it (no project or design here: the settings folder).
      const written = [project, recoveryDir()].flatMap((dir) => (existsSync(dir) ? readdirSync(dir).filter((f) => f.endsWith('.recovery.SoH')).map((f) => join(dir, f)) : []));
      expect(written.length).toBeGreaterThan(0);
      const path = written[0]!;
      const again = new RecoveryTrust(file, 'win32');
      expect(again.trusts('{"drydock":1}\n')).toBe(true);
      expect(again.trusts('{"drydock":2}\n')).toBe(false);
      again.remove(path);
      expect(new RecoveryTrust(file, 'win32').trusts('{"drydock":1}\n')).toBe(false);
    });

    it('a newer copy is offered with the open; Open the saved design removes it; an older one is offered as older', async () => {
      const h = createHandlers(deps);
      addOne(h, 1, inside());
      writeFileSync(copyOf(), 'copy');
      const r = (await h.initialFile(asTab(1)))!;
      expect(r).toMatchObject({ ok: true, path: inside(), recovery: { bytes: bytes('copy') } });
      expect(r.ok && r.recovery!.savedAt).toBeGreaterThan(1000 * 1000);
      settle(h, 1, r, true);
      state(h, 1, inside(), 'In', false);
      await h.dropRecovery(asTab(1));
      await keepers.get(1)!.settled();
      expect(existsSync(copyOf())).toBe(false);
      expect(readFileSync(inside(), 'utf8')).toBe('in');
      writeFileSync(copyOf(), 'old');
      utimesSync(copyOf(), 500, 500);
      expect(await h.openPath(asTab(1), inside())).toMatchObject({ recovery: { bytes: bytes('old'), older: true } });
    });

    it("a recovery copy opened is no file of the window: it is named after its source and becomes the window's copy", async () => {
      const h = createHandlers(deps);
      addOne(h, 1, copyOf());
      writeFileSync(copyOf(), 'copy');
      const r = (await h.initialFile(asTab(1)))!;
      expect(r).toMatchObject({ ok: true, path: copyOf(), unsavedAs: 'In' });
      expect(r).not.toHaveProperty('recovery');
      state(h, 1, null, 'In', true);
      settle(h, 1, r, true);
      expect(deps.registry.pathOf(asTab(1))).toBeNull();
      expect(deps.registry.findByPath(copyOf())).toBeNull();
      await keepers.get(1)!.tick();
      expect(readFileSync(copyOf(), 'utf8')).toBe('snap 1');
      expect(readFileSync(inside(), 'utf8')).toBe('in');
    });

    it("a crashed page's copy is written, and the reloaded window opens its file and is offered the copy", async () => {
      const h = createHandlers(deps);
      addOne(h, 1, inside());
      settle(h, 1, await h.initialFile(asTab(1)), true);
      state(h, 1, inside(), 'In', true);
      await h.pageGone(asTab(1));
      expect(readFileSync(copyOf(), 'utf8')).toBe('snap 1');
      // the reloaded page starts clean and untitled before it reads its start file: the copy stays
      state(h, 1, null, 'Untitled', false);
      await keepers.get(1)!.settled();
      expect(existsSync(copyOf())).toBe(true);
      const again = (await h.initialFile(asTab(1)))!;
      expect(again).toMatchObject({ ok: true, path: inside(), recovery: { bytes: bytes('snap 1') } });
    });

    it("the tab that opens a lost page's design never saved is told whose it was, once", async () => {
      const over: number[][] = [];
      deps.movedOver = (from, to) => void over.push([from, to]);
      const h = createHandlers(deps);
      addOne(h, 1);
      state(h, 1, null, 'Fresh', true);
      const { copy } = await h.pageGone(asTab(1));
      state(h, 1, null, 'Untitled', false);
      const open = async (n: number, file: string): Promise<void> => {
        tabs.addTab(asWin(1), asTab(n));
        h.addTab(asTab(n), asWin(1), file);
        settle(h, n, await h.initialFile(asTab(n)), true);
      };
      const other = join(project, 'Skiff (unsaved).recovery.SoH');
      writeFileSync(other, 'skiff');
      await open(11, other);
      expect(over).toEqual([]);
      await open(12, copy!);
      expect(over).toEqual([[1, 12]]);
      h.removeTab(asTab(12));
      await open(13, copy!);
      expect(over).toEqual([[1, 12]]);
    });

    it("a design page moved to about:blank is reloaded as a crashed one: its save dropped, its copy written, the tab's current file reopened, a repeat caught", async () => {
      const h = createHandlers(deps);
      addOne(h, 1, inside());
      settle(h, 1, await h.initialFile(asTab(1)), true);
      // The tab moved on from its first file to Two (as Save As moves it), with unsaved changes since, and a save of
      // them is under way.
      const two = join(project, 'Two.SoH');
      writeFileSync(two, 'two');
      deps.registry.setPath(asTab(1), two); // as a Save As's write does
      state(h, 1, two, 'Two', true);
      answers.push(0);
      const saving = h.closeTabAttempt(asTab(1));
      await saveRequested(1);
      const calls: string[] = [];
      const loopBoxes: unknown[] = [];
      const lossDeps: PageLostDeps = {
        pageReset: () => void calls.push('pageReset'),
        dropCalls: () => void calls.push('dropCalls'),
        hasTab: () => h.hasTab(asTab(1)),
        pageGone: () => {
          calls.push('pageGone');
          return h.pageGone(asTab(1));
        },
        reload: (url) => (calls.push(url === null ? 'reload' : 'load app page'), true),
        tell: (t) => void calls.push(`tell ${t}`),
        loopBox: (o) => void loopBoxes.push(o),
        dirty: () => true,
        warn: () => undefined,
      };
      const losses: number[] = [];
      await tabPageLost(lossDeps, losses, { how: 'moved', home: 'file:///app/index.html' }, 1_000_000);
      expect(calls).toEqual(['pageReset', 'dropCalls', 'pageGone', 'load app page']);
      // The save the old page was asked for is dropped, so the close it held up doesn't wait for good.
      expect(await saving).toBe('keep');
      // The copy of the unsaved work is written beside the tab's current file.
      expect(readFileSync(join(project, 'Two.recovery.SoH'), 'utf8')).toBe('snap 1');
      // The reloaded page opens the file the tab has now, not the one it first opened, and is offered the copy.
      state(h, 1, null, 'Untitled', false);
      expect(await h.initialFile(asTab(1))).toMatchObject({ ok: true, path: two, recovery: { bytes: bytes('snap 1') } });
      // Lost again within a minute: not reloaded, the box says where the work is.
      calls.length = 0;
      await tabPageLost(lossDeps, losses, { how: 'moved', home: 'file:///app/index.html' }, 1_030_000);
      expect(calls).toEqual(['pageReset', 'dropCalls', 'pageGone']);
      expect(loopBoxes).toHaveLength(1);
    });

    it('a never-saved design whose page moved to about:blank comes back blank with a note saying where its copy is', async () => {
      const h = createHandlers(deps);
      addOne(h, 1);
      state(h, 1, null, 'Skiff', true);
      const told: string[] = [];
      let reloaded = false;
      await tabPageLost(
        {
          pageReset: () => undefined,
          dropCalls: () => undefined,
          hasTab: () => h.hasTab(asTab(1)),
          pageGone: () => h.pageGone(asTab(1)),
          reload: (url) => (reloaded = url !== null),
          tell: (t) => void told.push(t),
          loopBox: () => undefined,
          dirty: () => true,
          warn: () => undefined,
        },
        [],
        { how: 'moved', home: 'file:///app/index.html' },
        1_000_000,
      );
      expect(reloaded).toBe(true);
      expect(told).toEqual([TEXT.recovery.afterCrashProject(join(project, 'Skiff (unsaved).recovery.SoH'))]);
      expect(await h.initialFile(asTab(1))).toBeNull();
    });

    describe('closing a window with unsaved tabs', () => {
      /** Window `win` holding `tabs` in strip order, as main makes them, each an untitled design named after it, clean. */
      function windowOf(h: Handlers, win: number, ...tabIds: number[]): void {
        tabs.addWindow(asWin(win));
        h.addWindow(asWin(win), { from: null });
        for (const t of tabIds) {
          tabs.addTab(asWin(win), asTab(t));
          h.addTab(asTab(t), asWin(win), null);
          state(h, t, null, `D${t}`, false);
        }
      }
      /** Tab `t`'s design edited (unsaved) and its recovery copy written: the copy's path. */
      async function edited(h: Handlers, t: number): Promise<string> {
        state(h, t, null, `D${t}`, true);
        await keepers.get(t)!.tick();
        const copy = join(project, `D${t} (unsaved).recovery.SoH`);
        expect(existsSync(copy)).toBe(true);
        return copy;
      }
      /** The page of tab `t` saves as asked: it reports the design clean, then answers yes. */
      async function pageSaves(h: Handlers, t: number, ok = true): Promise<void> {
        const token = await saveRequested(t);
        if (ok) state(h, t, join(project, `D${t}.SoH`), `D${t}`, false);
        h.saveDone(asTab(t), token, ok);
      }
      const saveRequests = (t: number): number => sent.filter((m) => m.id === t && m.channel === CHANNELS.saveRequest).length;
      let shown: number[];
      const show = (t: TabId): void => void shown.push(t);
      beforeEach(() => {
        shown = [];
      });

      it('a window with no unsaved tab closes; with one, the tab question; with two, one question listing both names', async () => {
        const h = createHandlers(deps);
        windowOf(h, 1, 10, 11);
        expect(await h.closeWindowAttempt(asWin(1), show)).toBe('close');
        expect(asked).toEqual([]);
        // One unsaved tab (of three): it is shown and asked today's question for it.
        windowOf(h, 2, 20, 21, 22);
        await edited(h, 21);
        answers.push(2);
        expect(await h.closeWindowAttempt(asWin(2), show)).toBe('keep');
        expect(asked).toHaveLength(1);
        expect(asked[0]!.message).toBe(TEXT.closeAsk('D21'));
        expect(shown).toEqual([21]);
        // Two unsaved tabs: one question, naming both in strip order, with Save All, Don't save and Cancel.
        windowOf(h, 3, 30, 31, 32);
        await edited(h, 32);
        await edited(h, 30);
        answers.push(2);
        expect(await h.closeWindowAttempt(asWin(3), show)).toBe('keep');
        expect(asked).toHaveLength(2);
        expect(asked[1]).toEqual({
          message: TEXT.tabs.closeWindowAsk,
          detail: TEXT.tabs.closeWindowList(['D30', 'D32']),
          buttons: [TEXT.buttons.saveAll, TEXT.buttons.dontSave, TEXT.buttons.cancel],
          cancelId: 2,
        });
        expect(shown).toEqual([21]); // the listing question shows no tab
      });

      it('Save All saves tab by tab and stops at a cancelled Save As, keeping every tab open', async () => {
        const h = createHandlers(deps);
        windowOf(h, 1, 10, 11, 12);
        for (const t of [10, 11, 12]) await edited(h, t);
        answers.push(0);
        const closing = h.closeWindowAttempt(asWin(1), show);
        await pageSaves(h, 10);
        await pageSaves(h, 11, false); // its Save As was cancelled
        expect(await closing).toBe('keep');
        expect(shown).toEqual([10, 11]);
        expect(saveRequests(12)).toBe(0);
        // The saved tab stays saved; the others stay unsaved, with their copies, and ask at their next close.
        expect(h.mayCloseTabNow(asTab(10))).toBe(true);
        expect(h.mayCloseTabNow(asTab(11))).toBe(false);
        expect(h.mayCloseTabNow(asTab(12))).toBe(false);
        expect(h.mayCloseWindowNow(asWin(1))).toBe(false);
        expect(existsSync(join(project, 'D11 (unsaved).recovery.SoH'))).toBe(true);
        expect(existsSync(join(project, 'D12 (unsaved).recovery.SoH'))).toBe(true);
        expect(asked).toHaveLength(1);
      });

      it("Don't Save discards every unsaved tab's copy and closes", async () => {
        const h = createHandlers(deps);
        windowOf(h, 1, 10, 11, 12);
        const copies = [await edited(h, 10), await edited(h, 12)];
        answers.push(1);
        expect(await h.closeWindowAttempt(asWin(1), show)).toBe('close');
        for (const c of copies) expect(existsSync(c)).toBe(false);
        expect(asked).toHaveLength(1);
        expect(saveRequests(10) + saveRequests(12)).toBe(0);
      });

      it('Cancel keeps the window and asks nothing more', async () => {
        const h = createHandlers(deps);
        windowOf(h, 1, 10, 11);
        const copies = [await edited(h, 10), await edited(h, 11)];
        answers.push(2);
        expect(await h.closeWindowAttempt(asWin(1), show)).toBe('keep');
        expect(asked).toHaveLength(1);
        expect(saveRequests(10) + saveRequests(11)).toBe(0);
        for (const c of copies) expect(existsSync(c)).toBe(true);
        expect(h.mayCloseTabNow(asTab(10))).toBe(false);
        expect(h.mayCloseTabNow(asTab(11))).toBe(false);
        expect(h.mayCloseWindowNow(asWin(1))).toBe(false);
      });

      it('a second close while the question shows keeps without asking again', async () => {
        let answer: (n: number) => void = () => undefined;
        deps.dialogs.ask = async (_w, q) => {
          asked.push(q);
          return new Promise<number>((r) => (answer = r));
        };
        const h = createHandlers(deps);
        windowOf(h, 1, 10, 11);
        await edited(h, 10);
        await edited(h, 11);
        const first = h.closeWindowAttempt(asWin(1), show);
        expect(await h.closeWindowAttempt(asWin(1), show)).toBe('keep');
        // Nor does a close of one of its tabs ask while the window's question shows.
        expect(await h.closeTabAttempt(asTab(10))).toBe('keep');
        expect(asked).toHaveLength(1);
        answer(2);
        expect(await first).toBe('keep');
        // Once it is answered, the next close asks again.
        const again = h.closeWindowAttempt(asWin(1), show);
        for (let i = 0; i < 20 && asked.length < 2; i++) await new Promise((r) => setTimeout(r, 0));
        expect(asked).toHaveLength(2);
        answer(2);
        expect(await again).toBe('keep');
      });

      it("a tab's own close question up: the window's listing question doesn't show over it, and the tab's flag stays", async () => {
        let answer: (n: number) => void = () => undefined;
        deps.dialogs.ask = async (_w, q) => {
          asked.push(q);
          return new Promise<number>((r) => (answer = r));
        };
        const h = createHandlers(deps);
        windowOf(h, 1, 10, 11);
        await edited(h, 10);
        await edited(h, 11);
        // Ctrl+W on tab 10: its question shows. A quit from another window asks this one: it keeps, asking nothing.
        const own = h.closeTabAttempt(asTab(10));
        expect(asked).toHaveLength(1);
        expect(await h.closeWindowAttempt(asWin(1), show)).toBe('keep');
        expect(asked).toHaveLength(1);
        // The tab's question is still the one up: a second Ctrl+W on it still keeps without asking.
        expect(await h.closeTabAttempt(asTab(10))).toBe('keep');
        expect(asked).toHaveLength(1);
        answer(2);
        expect(await own).toBe('keep');
      });

      it('after any close answer the window may close without asking again', async () => {
        const h = createHandlers(deps);
        // One unsaved tab, Don't save.
        windowOf(h, 1, 10, 11);
        await edited(h, 10);
        answers.push(1);
        expect(await h.closeWindowAttempt(asWin(1), show)).toBe('close');
        expect(h.mayCloseWindowNow(asWin(1))).toBe(true);
        // Two unsaved, Save All, both saved.
        windowOf(h, 2, 20, 21);
        await edited(h, 20);
        await edited(h, 21);
        answers.push(0);
        const saving = h.closeWindowAttempt(asWin(2), show);
        await pageSaves(h, 20);
        await pageSaves(h, 21);
        expect(await saving).toBe('close');
        expect(h.mayCloseWindowNow(asWin(2))).toBe(true);
        // No unsaved tab.
        windowOf(h, 3, 30);
        expect(await h.closeWindowAttempt(asWin(3), show)).toBe('close');
        expect(h.mayCloseWindowNow(asWin(3))).toBe(true);
        // Cancel.
        windowOf(h, 4, 40, 41);
        await edited(h, 40);
        answers.push(2);
        expect(await h.closeWindowAttempt(asWin(4), show)).toBe('keep');
        expect(h.mayCloseWindowNow(asWin(4))).toBe(false);
        // A tab answered for stays closable while its window closes, even if its page reports an edit meanwhile.
        state(h, 10, null, 'D10', true);
        expect(h.mayCloseTabNow(asTab(10))).toBe(true);
      });

      it("a tab edited during the question is asked about again, and Don't save on another keeps its copy until the close goes ahead", async () => {
        let edit: (() => void) | null = null;
        const ask = deps.dialogs.ask;
        deps.dialogs.ask = async (w, q) => {
          const n = await ask(w, q);
          // The question is open while Claude edits a tab; the edit lands before the answer.
          const e = edit;
          edit = null;
          e?.();
          return n;
        };
        const h = createHandlers(deps);
        windowOf(h, 1, 10, 11);
        const copy10 = await edited(h, 10);
        // Don't save on tab 10 while tab 11, clean when the window's close began, is edited: tab 11 is asked about, and
        // its Cancel keeps the window with tab 10 as it was.
        edit = () => state(h, 11, null, 'D11', true);
        answers.push(1, 2);
        expect(await h.closeWindowAttempt(asWin(1), show)).toBe('keep');
        expect(asked.map((q) => q.message)).toEqual([TEXT.closeAsk('D10'), TEXT.closeAsk('D11')]);
        expect(existsSync(copy10)).toBe(true);
        expect(h.mayCloseTabNow(asTab(10))).toBe(false);
        // Don't save for both, and an edit to one of them while the question shows: that one is asked again (Cancel).
        await keepers.get(11)!.tick();
        edit = () => state(h, 11, null, 'D11', true, 'Move');
        answers.push(1, 2);
        expect(await h.closeWindowAttempt(asWin(1), show)).toBe('keep');
        expect(asked.slice(2).map((q) => q.message)).toEqual([TEXT.tabs.closeWindowAsk, TEXT.closeAsk('D11')]);
        expect(existsSync(copy10)).toBe(true);
        expect(existsSync(join(project, 'D11 (unsaved).recovery.SoH'))).toBe(true);
        expect(h.mayCloseWindowNow(asWin(1))).toBe(false);
        // Save All, and a saved tab edited again before the rest are saved: it is asked about again (Don't save).
        answers.push(0, 1);
        const saving = h.closeWindowAttempt(asWin(1), show);
        await pageSaves(h, 10);
        state(h, 10, join(project, 'D10.SoH'), 'D10', true, 'Move');
        await pageSaves(h, 11);
        expect(await saving).toBe('close');
        expect(asked.slice(4).map((q) => q.message)).toEqual([TEXT.tabs.closeWindowAsk, TEXT.closeAsk('D10')]);
      });

      it("a copy that can't be deleted doesn't keep the window from closing", async () => {
        const h = createHandlers(deps);
        windowOf(h, 1, 10, 11);
        await edited(h, 10);
        await edited(h, 11);
        keepers.get(10)!.discard = async () => {
          throw new Error('locked');
        };
        answers.push(1);
        expect(await h.closeWindowAttempt(asWin(1), show)).toBe('close');
        expect(h.mayCloseWindowNow(asWin(1))).toBe(true);
        expect(existsSync(join(project, 'D11 (unsaved).recovery.SoH'))).toBe(false);
        // The window isn't left asking: a close now goes ahead without a question.
        expect(await h.closeWindowAttempt(asWin(1), show)).toBe('close');
        expect(asked).toHaveLength(1);
      });
    });

    it("Don't save at close removes the copy", async () => {
      const h = createHandlers(deps);
      addOne(h, 1);
      settle(h, 1, await h.openPath(asTab(1), inside()), true);
      state(h, 1, inside(), 'In', true);
      await keepers.get(1)!.tick();
      expect(existsSync(copyOf())).toBe(true);
      answers.push(1);
      expect(await h.closeTabAttempt(asTab(1))).toBe('close');
      expect(existsSync(copyOf())).toBe(false);
    });

    it("a copy a live window holds isn't listed as recovered, and opening or deleting it is refused with a reason", async () => {
      const h = createHandlers(deps);
      addOne(h, 1);
      addOne(h, 2);
      state(h, 1, null, 'Untitled', true);
      await keepers.get(1)!.tick();
      const live = 'Untitled (unsaved).recovery.SoH';
      expect(existsSync(join(project, live))).toBe(true);
      expect((await h.project(asTab(2)))!.recovered).toEqual([]);
      expect(await h.openRecovered(asTab(2), live)).toEqual({ ok: false, cancelled: false, message: TEXT.recovery.inUse(live) });
      expect(await h.discardRecovered(asTab(2), live)).toBe(TEXT.recovery.inUse(live));
      expect(existsSync(join(project, live))).toBe(true);
      // nor is it offered with its design to another window, nor opened there through File > Open
      const r = await h.openPath(asTab(2), join(project, live));
      expect(r).toEqual({ ok: false, cancelled: false, message: TEXT.recovery.inUse(join(project, live)) });
    });

    it('a recovered copy opens in a new tab beside an edited one, and is refused while another tab holds it', async () => {
      const h = createHandlers(deps);
      addOne(h, 1);
      const name = 'Skiff (unsaved).recovery.SoH';
      const copy = join(project, name);
      writeFileSync(copy, 'skiff');
      state(h, 1, null, 'Untitled', true);
      expect(await h.openRecovered(asTab(1), name)).toEqual({ ok: false, cancelled: true, elsewhere: true });
      expect(openedTabs).toEqual([{ win: 1, file: copy }]);
      // The new tab, as main makes it: it reads the copy as its first file and takes it.
      tabs.addTab(asWin(1), asTab(11));
      h.addTab(asTab(11), asWin(1), copy);
      const r = await h.initialFile(asTab(11));
      expect(r).toMatchObject({ ok: true, path: copy, unsavedAs: 'Skiff' });
      settle(h, 11, r, true);
      // Another tab, blank or not, is refused: tab 11 keeps the copy now.
      addOne(h, 2);
      expect(await h.openRecovered(asTab(2), name)).toEqual({ ok: false, cancelled: false, message: TEXT.recovery.inUse(name) });
      expect(await h.openPath(asTab(1), copy)).toEqual({ ok: false, cancelled: false, message: TEXT.recovery.inUse(copy) });
      expect(openedTabs).toHaveLength(1);
    });

    it('a tab opening the copy it keeps itself reads it there; a start file another tab keeps is refused and let go', async () => {
      const h = createHandlers(deps);
      addOne(h, 1);
      state(h, 1, null, 'Untitled', true);
      await keepers.get(1)!.tick();
      const live = join(project, 'Untitled (unsaved).recovery.SoH');
      expect(existsSync(live)).toBe(true);
      const own = await h.openPath(asTab(1), live);
      expect(own).toMatchObject({ ok: true, path: live });
      expect(openedTabs).toEqual([]);
      settle(h, 1, own, false); // the page's question was cancelled
      // A tab made with that copy (another tab keeps it) is refused, and claims it no longer.
      addOne(h, 2, live);
      expect(await h.initialFile(asTab(2))).toEqual({ ok: false, cancelled: false, message: TEXT.recovery.inUse(live) });
      expect(deps.registry.findByPath(live)).toBeNull();
    });

    it("a recovered copy taken by a new tab refreshes the window's project lists", async () => {
      const h = createHandlers(deps);
      addOne(h, 1);
      addOne(h, 2);
      const name = 'Skiff (unsaved).recovery.SoH';
      const copy = join(project, name);
      writeFileSync(copy, 'skiff');
      tabs.addTab(asWin(1), asTab(11));
      h.addTab(asTab(11), asWin(1), copy);
      const r = await h.initialFile(asTab(11));
      sent.length = 0;
      settle(h, 11, r, true);
      const told = sent.filter((m) => m.channel === CHANNELS.projectChanged).map((m) => m.id);
      expect(told.sort((x, y) => x - y)).toEqual([1, 11]);
      // What those lists read now leaves the copy out: tab 11 keeps it. Window 2's tabs weren't told.
      expect((await h.project(asTab(1)))!.recovered).toEqual([]);
    });

    it("a copy another window keeps for its design isn't offered with that design", async () => {
      const h = createHandlers(deps);
      addOne(h, 1, copyOf());
      addOne(h, 2, inside());
      writeFileSync(copyOf(), 'copy');
      const r = (await h.initialFile(asTab(1)))!;
      state(h, 1, null, 'In', true);
      settle(h, 1, r, true);
      await keepers.get(1)!.settled();
      expect(keepers.get(1)!.holds(copyOf())).toBe(true);
      expect(await h.initialFile(asTab(2))).not.toHaveProperty('recovery');
    });

    it("a tab's own recovery copy refused by the page leaves main on its file", async () => {
      // The one other path a tab holding a file reads in place: its own copy. The page refuses the bytes, so main stays
      // on In.SoH: it is still the tab's, the copy is no one's, and the next save goes to In.SoH without a warning.
      const h = createHandlers(deps);
      addOne(h, 1, inside());
      addOne(h, 2);
      settle(h, 1, await h.initialFile(asTab(1)), true);
      state(h, 1, inside(), 'In', true);
      await keepers.get(1)!.tick();
      expect(existsSync(copyOf())).toBe(true);
      const own = await h.openPath(asTab(1), copyOf());
      expect(own).toMatchObject({ ok: true, path: copyOf() });
      expect(openedTabs).toEqual([]);
      settle(h, 1, own, false);
      expect(await h.write(asTab(1), inside(), bytes('edited'), false, NO_COMPANION)).toEqual({ ok: true, path: inside(), notes: [] });
      expect(readFileSync(inside(), 'utf8')).toBe('edited');
      expect(await h.openPath(asTab(2), inside())).toEqual({ ok: false, cancelled: true, elsewhere: true });
      expect(focused).toEqual([1]);
    });

    it("a *.recovery.SoH Drydock didn't make opens unsaved but is never written or removed", async () => {
      const h = createHandlers(deps);
      const own = join(project, 'Own.recovery.SoH');
      addOne(h, 1, own);
      writeFileSync(own, 'mine');
      const r = (await h.initialFile(asTab(1)))!;
      expect(r).toMatchObject({ ok: true, unsavedAs: 'Own' });
      state(h, 1, null, 'Own', true);
      settle(h, 1, r, true);
      await keepers.get(1)!.tick();
      expect(readFileSync(own, 'utf8')).toBe('mine');
      expect(readFileSync(join(project, 'Own (unsaved).recovery.SoH'), 'utf8')).toBe('snap 1');
      state(h, 1, join(project, 'Own.SoH'), 'Own', false);
      await keepers.get(1)!.settled();
      expect(readFileSync(own, 'utf8')).toBe('mine');
    });

    it('a copy kept in the settings folder is offered when its design is opened', async () => {
      const h = createHandlers(deps);
      addOne(h, 1, inside());
      mkdirSync(recoveryDir(), { recursive: true });
      const standIn = standInsFor(recoveryDir(), copyOf())[0]!;
      writeFileSync(standIn, 'kept');
      expect(await h.initialFile(asTab(1))).toMatchObject({ ok: true, recovery: { bytes: bytes('kept') } });
    });

    it('after a crash the window says where a design never saved was kept', async () => {
      const h = createHandlers(deps);
      addOne(h, 1);
      state(h, 1, null, 'Untitled', true);
      const told = await h.pageGone(asTab(1));
      expect(told).toMatchObject({ copy: join(project, 'Untitled (unsaved).recovery.SoH'), notice: TEXT.recovery.afterCrashProject(join(project, 'Untitled (unsaved).recovery.SoH')), dirty: true, late: null });
      settings.update({ lastProject: null });
      addOne(h, 2);
      state(h, 2, null, 'Loose', true);
      expect((await h.pageGone(asTab(2))).notice).toBe(TEXT.recovery.afterCrashFile(join(recoveryDir(), 'Loose (unsaved).recovery.SoH')));
      // a saved design's copy is offered when the window opens it again: nothing more to say
      addOne(h, 3);
      settle(h, 3, await h.openPath(asTab(3), inside()), true);
      state(h, 3, inside(), 'In', true);
      expect(await h.pageGone(asTab(3))).toMatchObject({ copy: copyOf(), notice: null, late: null });
    });

    it("after a crash, the window's other tabs read their recovered lists again; other windows' tabs aren't told", async () => {
      const h = createHandlers(deps);
      addOne(h, 1);
      tabs.addTab(asWin(1), asTab(2));
      h.addTab(asTab(2), asWin(1), null);
      addOne(h, 3);
      state(h, 1, null, 'Skiff', true);
      sent.length = 0;
      const gone = await h.pageGone(asTab(1));
      expect(gone.copy).toBe(join(project, 'Skiff (unsaved).recovery.SoH'));
      expect(sent.filter((m) => m.channel === CHANNELS.projectChanged).map((m) => m.id)).toEqual([2]);
      // The copy is no tab's now: the other tab's list offers it.
      expect((await h.project(asTab(2)))!.recovered).toEqual(['Skiff (unsaved).recovery.SoH']);
    });

    it("a blank tab left by a crash of a design never saved, or by a start file it didn't take, still opens a design in a new tab", async () => {
      const h = createHandlers(deps);
      const blank = { path: null, name: 'Untitled', dirty: false, undoLabel: null, redoLabel: null };
      // A design never saved, crashed: the reloaded page is a blank one.
      addOne(h, 1);
      h.setDocumentState(asTab(1), { ...blank, dirty: true, undoLabel: 'Move' });
      await h.pageGone(asTab(1));
      h.setDocumentState(asTab(1), blank);
      expect(await h.openPath(asTab(1), inside())).toEqual({ ok: false, cancelled: true, elsewhere: true });
      expect(openedTabs).toEqual([{ win: 1, file: inside() }]);
      // A start file that can't be read: the tab stays blank, and an open from it still adds a tab.
      addOne(h, 3, join(project, 'Missing.SoH'));
      expect(await h.initialFile(asTab(3))).toMatchObject({ ok: false });
      h.setDocumentState(asTab(3), blank);
      const two = join(project, 'Two.SoH');
      writeFileSync(two, 'two');
      expect(await h.openPath(asTab(3), two)).toEqual({ ok: false, cancelled: true, elsewhere: true });
      expect(openedTabs.at(-1)).toEqual({ win: 3, file: two });
    });

    it("the crash flush doesn't wait for good on a busy worker", async () => {
      const h = createHandlers(deps);
      addOne(h, 1);
      state(h, 1, null, 'Untitled', true);
      snapHang = true;
      expect(await h.pageGone(asTab(1))).toMatchObject({ copy: null, notice: null, dirty: true });
      await h.flushAll();
    });

    it('an older copy beside the design is offered as older; once discarded, nothing more is said in this session or the next', async () => {
      writeFileSync(copyOf(), 'old');
      utimesSync(copyOf(), 500, 500); // the design (1000) was saved after it
      const h = createHandlers(deps);
      addOne(h, 1, inside());
      const r = (await h.initialFile(asTab(1)))!;
      expect(r).toMatchObject({ ok: true, recovery: { bytes: bytes('old'), older: true } });
      state(h, 1, inside(), 'In', false);
      settle(h, 1, r, true);
      await h.dropRecovery(asTab(1));
      await keepers.get(1)!.settled();
      expect(existsSync(copyOf())).toBe(false);
      state(h, 1, inside(), 'In', true);
      await keepers.get(1)!.tick();
      expect(readFileSync(copyOf(), 'utf8')).toBe('snap 1');
      state(h, 1, inside(), 'In', false); // saved
      await keepers.get(1)!.settled();
      expect(existsSync(copyOf())).toBe(false);
      dropOne(h, 1);
      // the next session
      const h2 = createHandlers(deps);
      addOne(h2, 2, inside());
      const r2 = (await h2.initialFile(asTab(2)))!;
      expect(r2).not.toHaveProperty('recovery');
      settle(h2, 2, r2, true);
      state(h2, 2, inside(), 'In', true);
      await keepers.get(2)!.tick();
      expect(readFileSync(copyOf(), 'utf8')).toBe('snap 1');
      expect(told).toEqual([]);
    });

    it('a crash flush slower than the wait still ends in a copy, and the window is told where', async () => {
      const h = createHandlers(deps);
      addOne(h, 1);
      state(h, 1, null, 'Untitled', true);
      let open!: () => void;
      snapGate = new Promise<void>((r) => (open = r));
      const r = await h.pageGone(asTab(1));
      expect(r).toMatchObject({ copy: null, notice: null, dirty: true });
      open();
      const copy = join(project, 'Untitled (unsaved).recovery.SoH');
      expect(await r.late).toEqual({ copy, notice: TEXT.recovery.lateCopy(copy) });
      expect(readFileSync(copy, 'utf8')).toBe('snap 1');
    });

    it('a crash flush that never comes says the latest changes were lost, and names an earlier copy', async () => {
      deps.lateWaitMs = 50;
      const h = createHandlers(deps);
      addOne(h, 1);
      settle(h, 1, await h.openPath(asTab(1), inside()), true);
      state(h, 1, inside(), 'In', true);
      await keepers.get(1)!.tick();
      snapSeq = 2;
      snapHang = true;
      const r = await h.pageGone(asTab(1));
      expect(r).toMatchObject({ copy: copyOf(), notice: null, dirty: true });
      expect(await r.late).toEqual({ copy: copyOf(), notice: TEXT.recovery.lostLatestOlder('In', copyOf()), lost: true });
      addOne(h, 2);
      state(h, 2, null, 'Untitled', true);
      expect(await (await h.pageGone(asTab(2))).late).toEqual({ copy: null, notice: TEXT.recovery.lostLatest('Untitled'), lost: true });
    });

    it('a closed window lets go of its copy names', async () => {
      const h = createHandlers(deps);
      addOne(h, 1);
      state(h, 1, null, 'Untitled', true);
      await keepers.get(1)!.tick();
      expect(claims.size).toBeGreaterThan(0);
      dropOne(h, 1);
      expect(claims.size).toBe(0);
    });

    it.each(['Restore', 'Discard'] as const)(
      'a late crash copy lands in its own file whatever the reopened window does with the earlier copy (%s)',
      async (answer) => {
        const h = createHandlers(deps);
        addOne(h, 1, inside());
        settle(h, 1, await h.initialFile(asTab(1)), true);
        state(h, 1, inside(), 'In', true);
        await keepers.get(1)!.tick(); // the earlier copy, beside the design
        snapSeq = 2;
        let open!: () => void;
        snapGate = new Promise<void>((r) => (open = r));
        const gone = await h.pageGone(asTab(1));
        expect(gone.late).not.toBeNull();
        // the reloaded window opens the design and is offered the earlier copy
        state(h, 1, null, 'Untitled', false);
        const r = await h.openPath(asTab(1), inside());
        expect(r).toMatchObject({ ok: true, recovery: { bytes: bytes('snap 1') } });
        if (answer === 'Restore') {
          state(h, 1, inside(), 'In', true);
          settle(h, 1, r, true);
        } else {
          state(h, 1, inside(), 'In', false);
          settle(h, 1, r, true);
          await h.dropRecovery(asTab(1));
        }
        open();
        const late = await gone.late!;
        expect(late.copy).not.toBeNull();
        // after Restore the earlier copy is the window's: the late one goes elsewhere. After Discard its name is free.
        if (answer === 'Restore') expect(late.copy).not.toBe(copyOf());
        expect(late.notice).toBe(TEXT.recovery.lateCopy(late.copy!));
        await keepers.get(1)!.tick();
        await keepers.get(1)!.settled();
        expect(readFileSync(late.copy!, 'utf8')).toBe('snap 2');
        // after the window closes, the next open offers the newest copy, and names the other when it is still there
        dropOne(h, 1);
        addOne(h, 2, inside());
        const again = (await h.initialFile(asTab(2)))!;
        expect(again).toMatchObject({ ok: true, recovery: { bytes: bytes('snap 2') } });
        if (answer === 'Restore') expect(again.ok && again.recovery!.others).toHaveLength(1);
        else expect(again.ok && again.recovery!.others).toBeUndefined();
      },
    );

    it('a late crash copy that lands after its window closed is offered by the next window to open the design', async () => {
      const h = createHandlers(deps);
      addOne(h, 1, inside());
      settle(h, 1, await h.initialFile(asTab(1)), true);
      state(h, 1, inside(), 'In', true);
      let open!: () => void;
      snapGate = new Promise<void>((r) => (open = r));
      const gone = await h.pageGone(asTab(1));
      dropOne(h, 1);
      open();
      const late = await gone.late!;
      expect(late.copy).not.toBeNull();
      addOne(h, 2, inside());
      expect(await h.initialFile(asTab(2))).toMatchObject({ ok: true, recovery: { bytes: bytes('snap 1') } });
    });

    it("Don't save on close returns while a tool call holds the worker", async () => {
      const h = createHandlers(deps);
      addOne(h, 1);
      settle(h, 1, await h.openPath(asTab(1), inside()), true);
      state(h, 1, inside(), 'In', true);
      await keepers.get(1)!.tick();
      snapSeq = 2;
      snapHang = true; // a long tool call: the worker gives no snapshot
      void keepers.get(1)!.tick();
      answers.push(1);
      expect(await h.closeTabAttempt(asTab(1))).toBe('close');
      expect(existsSync(copyOf())).toBe(false);
    });

    it('an older copy in the settings folder is offered as older, like one beside the design', async () => {
      const h = createHandlers(deps);
      addOne(h, 1, inside());
      mkdirSync(recoveryDir(), { recursive: true });
      const standIn = standInsFor(recoveryDir(), copyOf())[0]!;
      writeFileSync(standIn, 'kept');
      utimesSync(standIn, 500, 500);
      expect(await h.initialFile(asTab(1))).toMatchObject({ ok: true, recovery: { bytes: bytes('kept'), older: true } });
    });

    it("after the whole app stopped, a never-saved design's copy in the settings folder is offered, with or without a project", async () => {
      settings.update({ lastProject: null });
      mkdirSync(recoveryDir(), { recursive: true });
      const kept = join(recoveryDir(), 'Loose (unsaved).recovery.SoH');
      writeFileSync(kept, 'loose');
      writeFileSync(join(recoveryDir(), 'Loose (unsaved).recovery.drydock.json'), '{}');
      writeFileSync(standInsFor(recoveryDir(), copyOf())[0]!, 'stand-in');                      // a saved design's copy: offered with its design, not here
      const h = createHandlers(deps);
      addOne(h, 1);
      expect(await h.project(asTab(1))).toBeNull();
      expect(await h.keptCopies(asTab(1))).toEqual(['Loose (unsaved).recovery.SoH']);
      expect(await h.startNotice()).toBe(TEXT.recovery.keptAtStart(1));
      // A window with no tab lists the same copy on its start page.
      expect(await h.keptForWindow(asWin(1))).toMatchObject([{ file: 'Loose (unsaved).recovery.SoH', place: 'settings', name: 'Loose' }]);
      expect(await h.openRecovered(asTab(1), 'Loose (unsaved).recovery.SoH')).toMatchObject({ ok: false });   // not in a project
      // It opens in a new tab of window 1 (tab 3, as main makes it), which reads it as its start file.
      expect(await h.openRecovered(asTab(1), 'Loose (unsaved).recovery.SoH', 'settings')).toEqual({ ok: false, cancelled: true, elsewhere: true });
      expect(openedTabs).toEqual([{ win: 1, file: kept }]);
      tabs.addTab(asWin(1), asTab(3));
      h.addTab(asTab(3), asWin(1), kept);
      const r = (await h.initialFile(asTab(3)))!;
      expect(r).toMatchObject({ ok: true, path: kept, unsavedAs: 'Loose' });
      settle(h, 3, r, true);
      state(h, 3, null, 'Loose', true);
      // the window holds it now: not listed for another window, and no window may discard it
      addOne(h, 2);
      expect(await h.keptCopies(asTab(2))).toEqual([]);
      expect(await h.discardRecovered(asTab(2), 'Loose (unsaved).recovery.SoH', 'settings')).toBe(TEXT.recovery.inUse('Loose (unsaved).recovery.SoH'));
      expect(existsSync(kept)).toBe(true);
    });

    it("a copy in the settings folder no window holds can be discarded from the list, with its companion", async () => {
      mkdirSync(recoveryDir(), { recursive: true });
      const kept = join(recoveryDir(), 'Loose (unsaved).recovery.SoH');
      writeFileSync(kept, 'loose');
      writeFileSync(join(recoveryDir(), 'Loose (unsaved).recovery.drydock.json'), '{}');
      const h = createHandlers(deps);
      addOne(h, 1);
      expect(await h.discardRecovered(asTab(1), 'Loose (unsaved).recovery.SoH', 'settings')).toBeNull();
      expect(existsSync(kept)).toBe(false);
      expect(existsSync(join(recoveryDir(), 'Loose (unsaved).recovery.drydock.json'))).toBe(false);
      expect(await h.keptCopies(asTab(1))).toEqual([]);
      expect(await h.startNotice()).toBeNull();
    });

    it('the project lists its unsaved copies; only those can be opened or discarded through the list', async () => {
      const h = createHandlers(deps);
      addOne(h, 1);
      const loose = join(project, 'Untitled (unsaved).recovery.SoH');
      writeFileSync(loose, 'unsaved');
      writeFileSync(join(project, 'Untitled (unsaved).recovery.drydock.json'), '{}');
      writeFileSync(copyOf(), 'copy');
      expect(await h.project(asTab(1))).toMatchObject({ designs: ['In.SoH'], recovered: ['Untitled (unsaved).recovery.SoH'] });
      expect(await h.openRecovered(asTab(1), 'In.recovery.SoH')).toMatchObject({ ok: false, cancelled: false });
      expect(await h.openRecovered(asTab(1), '../elsewhere/Out.SoH')).toMatchObject({ ok: false, cancelled: false });
      // It opens in a new tab of window 1 (tab 3, as main makes it), which reads it as its start file.
      expect(await h.openRecovered(asTab(1), 'Untitled (unsaved).recovery.SoH')).toEqual({ ok: false, cancelled: true, elsewhere: true });
      expect(openedTabs).toEqual([{ win: 1, file: loose }]);
      tabs.addTab(asWin(1), asTab(3));
      h.addTab(asTab(3), asWin(1), loose);
      const r = (await h.initialFile(asTab(3)))!;
      expect(r).toMatchObject({ ok: true, path: loose, unsavedAs: 'Untitled' });
      // while the read waits for the page, the copy isn't deleted; once the page says no, it may be
      await h.discardRecovered(asTab(1), 'Untitled (unsaved).recovery.SoH');
      expect(existsSync(loose)).toBe(true);
      settle(h, 3, r, false);
      expect(await h.discardRecovered(asTab(1), 'In.recovery.SoH')).toBeNull();
      expect(existsSync(copyOf())).toBe(true);
      await h.discardRecovered(asTab(1), 'Untitled (unsaved).recovery.SoH');
      expect(existsSync(loose)).toBe(false);
      expect(existsSync(join(project, 'Untitled (unsaved).recovery.drydock.json'))).toBe(false);
    });
  });

  describe('recent files', () => {
    const pane = (): string[] => settings.read().recentFiles;

    it('an accepted open and a Save As add the file to recentFiles; File › New adds nothing', async () => {
      const told: number[] = [];
      deps.settingsChanged = () => told.push(1);
      const h = createHandlers(deps);
      const inside = join(project, 'In.SoH');
      addOne(h, 1, inside);
      expect(pane()).toEqual([]);
      settle(h, 1, await h.initialFile(asTab(1)), true);
      expect(pane()).toEqual([inside]);
      expect(told.length).toBeGreaterThan(0); // every window's strip hears of it
      settle(h, 1, await h.openPath(asTab(1), inside), false); // refused by the page: no change
      h.cleared(asTab(1)); // File › New
      expect(pane()).toEqual([inside]);
      const target = join(project, 'New.SoH');
      saveTargets.push(target);
      expect(await h.saveAsDialog(asTab(1), 'New.SoH', bytes('y'), NO_COMPANION)).toMatchObject({ ok: true, path: target });
      expect(pane()).toEqual([target, inside]);
      // A save to the same path again changes nothing.
      expect(await h.write(asTab(1), target, bytes('z'), true, NO_COMPANION)).toMatchObject({ ok: true });
      expect(pane()).toEqual([target, inside]);
    });

    it('a re-read after "changed on disk" and a recovery copy never go to the front of the list', async () => {
      const h = createHandlers(deps);
      const first = join(project, 'First.SoH');
      const second = join(project, 'Second.SoH');
      writeFileSync(first, 'x');
      writeFileSync(second, 'x');
      settings.update({ recentFiles: [second, first] });
      addOne(h, 1, first);
      settle(h, 1, await h.initialFile(asTab(1)), true);
      expect(pane()).toEqual([first, second]);
      settings.update({ recentFiles: [second, first] }); // the user opened Second since
      writeFileSync(first, 'changed outside');
      settle(h, 1, await h.reread(asTab(1)), true);
      expect(pane()).toEqual([second, first]);
      // A "Recovered, never saved" copy is no recent file, however it was opened.
      const copy = join(project, 'Lost (unsaved).recovery.SoH');
      writeFileSync(copy, 'x');
      settle(h, 1, await h.openPath(asTab(1), copy), true);
      expect(pane()).toEqual([second, first]);
    });

    it("openRecent opens a path from the list in a new tab, and ignores a path that isn't in the list", async () => {
      const h = createHandlers(deps);
      const listed = join(project, 'Listed.SoH');
      const other = join(project, 'Other.SoH');
      writeFileSync(listed, 'x');
      writeFileSync(other, 'x');
      settings.update({ recentFiles: [listed] });
      addOne(h, 1);
      await h.openRecent(asWin(1), listed);
      expect(openedTabs).toEqual([{ win: 1, file: listed }]);
      // A file that exists but isn't in main's list, a relative path, a non-string, a window main doesn't have.
      await h.openRecent(asWin(1), other);
      await h.openRecent(asWin(1), 'Listed.SoH');
      await h.openRecent(asWin(1), 7);
      await h.openRecent(asWin(9), listed);
      expect(openedTabs).toHaveLength(1);
      expect(asked).toEqual([]);
    });

    it("openRecent checks the disk without holding main's thread, and opens nothing if the window went meanwhile", async () => {
      // A file on an offline share can take seconds to answer: the check is awaited, so the call returns before it ends.
      const h = createHandlers(deps);
      const listed = join(project, 'Listed.SoH');
      writeFileSync(listed, 'x');
      settings.update({ recentFiles: [listed] });
      addOne(h, 1);
      addOne(h, 2);
      const opening = h.openRecent(asWin(1), listed);
      expect(openedTabs).toEqual([]);
      await opening;
      expect(openedTabs).toEqual([{ win: 1, file: listed }]);
      // Window 2 closes while its check runs: nothing opens, and the file stays listed.
      const late = h.openRecent(asWin(2), listed);
      dropOne(h, 2);
      await late;
      expect(openedTabs).toHaveLength(1);
      expect(pane()).toEqual([listed]);
    });

    it('openRecent on a file that is gone says so and drops it from the list when asked to, and opens nothing', async () => {
      const h = createHandlers(deps);
      const keep = join(project, 'Keep.SoH');
      const gone = join(project, 'Gone.SoH');
      writeFileSync(keep, 'x');
      settings.update({ recentFiles: [gone, keep] });
      addOne(h, 1);
      // Keep It, or closing the question: the list stays.
      await h.openRecent(asWin(1), gone);
      expect(pane()).toEqual([gone, keep]);
      asked.length = 0;
      answers.push(0);
      await h.openRecent(asWin(1), gone);
      expect(openedTabs).toEqual([]);
      expect(pane()).toEqual([keep]);
      expect(asked).toHaveLength(1);
      expect(asked[0]!.message).toBe(TEXT.empty.recentGone('Gone'));
      expect(asked[0]!.message).not.toContain(project);
    });
  });

  it("the document worker is told the design's path after each accepted open, a New and a save to a new path", async () => {
    const metas: [number, string | null][] = [];
    deps.docMeta = (id, path) => metas.push([id, path]);
    const h = createHandlers(deps);
    const inside = join(project, 'In.SoH');
    addOne(h, 1, inside);
    settle(h, 1, await h.initialFile(asTab(1)), true);
    expect(metas).toEqual([[1, inside]]);
    settle(h, 1, await h.openPath(asTab(1), inside), false); // the same file again, refused by the page: nothing
    expect(metas).toEqual([[1, inside]]);
    settle(h, 1, await h.openPath(asTab(1), inside), true); // and accepted: the worker's open cleared its path
    expect(metas).toEqual([[1, inside], [1, inside]]);
    expect(await h.write(asTab(1), inside, bytes('x'), true, NO_COMPANION)).toMatchObject({ ok: true }); // the same path: nothing
    expect(metas).toHaveLength(2);
    const target = join(project, 'New.SoH');
    saveTargets.push(target);
    expect(await h.saveAsDialog(asTab(1), 'New.SoH', bytes('y'), NO_COMPANION)).toMatchObject({ ok: true, path: target });
    expect(metas.at(-1)).toEqual([1, target]);
    expect(h.madeAtOf(asTab(1))).toBe(inside); // a save elsewhere leaves the file the design was opened from
    h.cleared(asTab(1));
    expect(h.madeAtOf(asTab(1))).toBeNull();
    expect(metas.at(-1)).toEqual([1, null]);
    expect(metas).toHaveLength(4);
  });

  it("a save to a new folder takes the design's pictures along, by Claude's save and by Save As alike", async () => {
    const h = createHandlers(deps);
    const pictured = (file: string) => ({ text: JSON.stringify({ references: [{ file }] }), overExisting: '{}', unreadable: false });
    mkdirSync(join(project, 'references'));
    writeFileSync(join(project, 'references', 'side.png'), 'side');
    // An unsaved design keeps its pictures in the project folder; Claude saves it into a subfolder.
    addOne(h, 1);
    mkdirSync(join(project, 'sub'));
    const sub = join(project, 'sub', 'New.SoH');
    expect(await h.write(asTab(1), sub, bytes('one'), true, pictured('references/side.png'))).toMatchObject({ ok: true, path: sub, notes: [] });
    expect(readFileSync(join(project, 'sub', 'references', 'side.png'), 'utf8')).toBe('side');
    // Moved again by Claude, to another folder: the pictures come from the saved design's folder.
    writeFileSync(join(project, 'sub', 'references', 'top.png'), 'top');
    mkdirSync(join(project, 'moved'));
    const moved = join(project, 'moved', 'Moved.SoH');
    expect(await h.write(asTab(1), moved, bytes('two'), true, pictured('references/top.png'))).toMatchObject({ ok: true, path: moved });
    expect(readFileSync(join(project, 'moved', 'references', 'top.png'), 'utf8')).toBe('top');
    // Save As to yet another folder does the same.
    mkdirSync(join(project, 'again'));
    const again = join(project, 'again', 'Again.SoH');
    saveTargets.push(again);
    expect(await h.saveAsDialog(asTab(1), 'Again.SoH', bytes('three'), pictured('references/top.png'))).toMatchObject({ ok: true, path: again });
    expect(readFileSync(join(project, 'again', 'references', 'top.png'), 'utf8')).toBe('top');
    // A picture that can't be found is named in the save's notes; the design is still saved.
    const last = join(project, 'Last.SoH');
    const r = await h.write(asTab(1), last, bytes('four'), true, pictured('references/gone.png'));
    expect(r).toMatchObject({ ok: true, path: last });
    expect((r as { notes: string[] }).notes.join(' ')).toContain('references/gone.png');
  });

  it("Save As into a folder with another picture of the same name stores this one as 'side 2.png', in the companion too", async () => {
    const names = renamer();
    const h = createHandlers({ ...deps, saveText: names.saveText });
    const comp = { text: `${JSON.stringify({ references: [{ id: 'ref-1', file: 'references/side.png' }] }, null, 2)}
`, overExisting: '{}', unreadable: false };
    mkdirSync(join(project, 'references'));
    writeFileSync(join(project, 'references', 'side.png'), 'ours');
    addOne(h, 1);
    mkdirSync(join(project, 'there', 'references'), { recursive: true });
    writeFileSync(join(project, 'there', 'references', 'side.png'), 'theirs');
    const target = join(project, 'there', 'Ours.SoH');
    saveTargets.push(target);
    expect(await h.saveAsDialog(asTab(1), 'Ours.SoH', bytes('one'), names.of(comp))).toEqual({ ok: true, path: target, notes: [], renamed: { 'references/side.png': 'references/side 2.png' } });
    expect(readFileSync(join(project, 'there', 'references', 'side.png'), 'utf8')).toBe('theirs');
    expect(readFileSync(join(project, 'there', 'references', 'side 2.png'), 'utf8')).toBe('ours');
    const written = JSON.parse(textBehind(target, bytes('one').length)!) as { references: { file: string }[] };
    expect(written.references.map((p) => p.file)).toEqual(['references/side 2.png']);
  });

  it("Save As takes the texture list's sources along, and a renamed one is in the answer for the page to follow (fix round 1, I4)", async () => {
    const names = renamer();
    const h = createHandlers({ ...deps, saveText: names.saveText });
    const tex = { id: 'tex-1', name: 'Sign', source: { file: 'textures/sign.png' }, depth: 8, dither: false, repeats: false, place: null };
    const comp = { text: `${JSON.stringify({ drydock: 1, surface: { textures: [tex], pins: [0, 1], repeatSize: null } }, null, 2)}
`, overExisting: '{}', unreadable: false };
    mkdirSync(join(project, 'textures'));
    writeFileSync(join(project, 'textures', 'sign.png'), 'ours');
    addOne(h, 1);
    mkdirSync(join(project, 'there2', 'textures'), { recursive: true });
    writeFileSync(join(project, 'there2', 'textures', 'sign.png'), 'theirs');
    const target = join(project, 'there2', 'Ours.SoH');
    saveTargets.push(target);
    const r = await h.saveAsDialog(asTab(1), 'Ours.SoH', bytes('one'), names.of(comp));
    expect(r).toMatchObject({ ok: true, path: target, renamed: { 'textures/sign.png': 'textures/sign 2.png' } });
    expect(readFileSync(join(project, 'there2', 'textures', 'sign 2.png'), 'utf8')).toBe('ours');
    expect(readFileSync(join(project, 'there2', 'textures', 'sign.png'), 'utf8')).toBe('theirs');
    expect((r as { notes: string[] }).notes.join(' ')).toContain('textures/sign 2.png');
    const written = JSON.parse(textBehind(target, bytes('one').length)!) as { surface: { textures: { source: { file: string } }[] } };
    expect(written.surface.textures[0]!.source.file).toBe('textures/sign 2.png');
  });

  // Final review triage T2-2: the save handler's texture wiring, the plain case: a source and the file it was made from
  // go along by Claude's save and by Save As, and a source that can't be found is named in the notes.
  it("a save to a new folder takes the texture list's sources and originals along, and names a missing one", async () => {
    const h = createHandlers(deps);
    const tex = (id: string, file: string, original?: string) => ({ id, name: id, source: { file, ...(original ? { original } : {}) }, depth: 8, dither: false, repeats: false, place: null });
    const comp = (...t: ReturnType<typeof tex>[]) => ({ text: `${JSON.stringify({ drydock: 1, surface: { textures: t, pins: [0, 1], repeatSize: null } }, null, 2)}\n`, overExisting: '{}', unreadable: false });
    mkdirSync(join(project, 'textures'));
    writeFileSync(join(project, 'textures', 'plates.png'), 'png');
    writeFileSync(join(project, 'textures', 'plates.jpg'), 'jpg');
    addOne(h, 1);
    // Claude saves the unsaved design into a subfolder: both files go along, under their own names.
    mkdirSync(join(project, 'sub'));
    const sub = join(project, 'sub', 'New.SoH');
    expect(await h.write(asTab(1), sub, bytes('one'), true, comp(tex('tex-1', 'textures/plates.png', 'textures/plates.jpg')))).toMatchObject({ ok: true, path: sub, notes: [] });
    expect(readFileSync(join(project, 'sub', 'textures', 'plates.png'), 'utf8')).toBe('png');
    expect(readFileSync(join(project, 'sub', 'textures', 'plates.jpg'), 'utf8')).toBe('jpg');
    // Save As to another folder takes them from the saved design's folder; one missing is named, the design still saved.
    writeFileSync(join(project, 'sub', 'textures', 'sign.png'), 'sign');
    mkdirSync(join(project, 'again'));
    const again = join(project, 'again', 'Again.SoH');
    saveTargets.push(again);
    const r = await h.saveAsDialog(asTab(1), 'Again.SoH', bytes('two'), comp(tex('tex-1', 'textures/sign.png'), tex('tex-2', 'textures/gone.png')));
    expect(r).toMatchObject({ ok: true, path: again });
    expect(readFileSync(join(project, 'again', 'textures', 'sign.png'), 'utf8')).toBe('sign');
    expect((r as { notes: string[] }).notes.join(' ')).toContain('textures/gone.png');
  });

  // Surface B Task 4 (R11, R16): a save writes the unsaved images into the textures folder before the companion, never
  // copies them, and answers which it wrote; one stored under a new name is renamed in the companion written.
  it('a save writes the unsaved images before the companion, and Save As writes them into the new folder', async () => {
    const names = renamer();
    const h = createHandlers({ ...deps, saveText: names.saveText });
    // A real PNG (main reads its size before it writes it: review I6).
    const png = rgbaPng(2, 1, Uint8Array.of(9, 9, 9, 255, 200, 10, 10, 255));
    const tex = { id: 'tex-1', name: 'Hull', source: { file: 'textures/hull-relaid-1.png' }, depth: 32, dither: false, repeats: false, place: { slot: 2 } };
    const comp = { text: `${JSON.stringify({ drydock: 1, surface: { textures: [tex], pins: [0, 1], repeatSize: null } }, null, 2)}\n`, overExisting: '{}', unreadable: false, unsaved: { 'textures/hull-relaid-1.png': Buffer.from(png).toString('base64') } };
    // A file an earlier save left under that name with other bytes: never written over.
    mkdirSync(join(project, 'sub', 'textures'), { recursive: true });
    writeFileSync(join(project, 'sub', 'textures', 'hull-relaid-1.png'), 'old');
    addOne(h, 1);
    const sub = join(project, 'sub', 'New.SoH');
    const r = await h.write(asTab(1), sub, bytes('one'), true, names.of(comp));
    expect(r).toMatchObject({ ok: true, path: sub, notes: [], written: { 'textures/hull-relaid-1.png': 'textures/hull-relaid-1 2.png' } });
    expect(new Uint8Array(readFileSync(join(project, 'sub', 'textures', 'hull-relaid-1 2.png')))).toEqual(png);
    expect(readFileSync(join(project, 'sub', 'textures', 'hull-relaid-1.png'), 'utf8')).toBe('old');
    // The companion written names the file on disk.
    expect(textBehind(sub, bytes('one').length)).toContain('textures/hull-relaid-1 2.png');
    // Save As to another folder: the unsaved image goes in there, and nothing says it couldn't be copied.
    mkdirSync(join(project, 'again'));
    const again = join(project, 'again', 'Again.SoH');
    saveTargets.push(again);
    const r2 = await h.saveAsDialog(asTab(1), 'Again.SoH', bytes('two'), names.of(comp));
    expect(r2).toMatchObject({ ok: true, path: again, notes: [], written: { 'textures/hull-relaid-1.png': 'textures/hull-relaid-1.png' } });
    expect(new Uint8Array(readFileSync(join(project, 'again', 'textures', 'hull-relaid-1.png')))).toEqual(png);
  });

  it('Add from link: main checks what the page sends, then hands the links to the download for that window', async () => {
    const asked: [number, string[], string][] = [];
    const h = createHandlers({ ...deps, fetchLinks: async (id, urls, from) => (asked.push([id, urls, from]), urls.map((url) => ({ url, ok: false as const, why: 'no' }))) });
    addOne(h, 1);
    expect(await h.fetchReferenceLinks(asTab(1), ['https://a.test/x.png'])).toEqual([{ url: 'https://a.test/x.png', ok: false, why: 'no' }]);
    // The page's own call is the user's: its approval doesn't say Claude asked.
    expect(asked).toEqual([[1, ['https://a.test/x.png'], 'user']]);
    for (const bad of ['https://a.test/x.png', [7], Array.from({ length: 101 }, () => 'x'), ['x'.repeat(9000)]]) {
      expect(await h.fetchReferenceLinks(asTab(1), bad)).toEqual([{ url: '', ok: false, why: TEXT.reference.badCall }]);
    }
    expect(asked).toHaveLength(1);
    // With no download wired in, every link is refused, and nothing is fetched.
    const none = createHandlers(deps);
    addOne(none, 2);
    expect(await none.fetchReferenceLinks(asTab(2), ['https://a.test/x.png'])).toEqual([{ url: 'https://a.test/x.png', ok: false, why: TEXT.reference.notApproved('https://a.test/x.png') }]);
  });

  it("an unsaved design's pictures stay with it when the user opens another project folder; File > New lets go", async () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    const png = pngOf('side');
    expect(await h.storeReference(asTab(1), 'side.png', png)).toEqual({ ok: true, file: 'references/side.png' });
    expect(existsSync(join(project, 'references', 'side.png'))).toBe(true);
    const other = join(base, 'other');
    mkdirSync(other);
    picks.push(other);
    await h.openFolderDialog(asTab(1));
    // still read from the folder it was kept in
    expect(await h.readReference(asTab(1), 'references/side.png')).toEqual({ ok: true, bytes: png });
    // and Save As into the new project takes it along
    const target = join(other, 'New.SoH');
    saveTargets.push(target);
    const comp = { text: JSON.stringify({ references: [{ file: 'references/side.png' }] }), overExisting: '{}', unreadable: false };
    expect(await h.saveAsDialog(asTab(1), 'New.SoH', bytes('one'), comp)).toMatchObject({ ok: true, path: target, notes: [] });
    expect(new Uint8Array(readFileSync(join(other, 'references', 'side.png')))).toEqual(png);
    // a new design keeps its pictures in the project open now
    h.cleared(asTab(1));
    picks.push(project);
    await h.openFolderDialog(asTab(1));
    expect(await h.storeReference(asTab(1), 'top.png', pngOf('top'))).toEqual({ ok: true, file: 'references/top.png' });
    expect(existsSync(join(project, 'references', 'top.png'))).toBe(true);
    picks.push(other);
    await h.openFolderDialog(asTab(1));
    expect(await h.readReference(asTab(1), 'references/top.png')).toEqual({ ok: true, bytes: pngOf('top') });
  });

  it("a save lets go of an unsaved design's picture folder: after Open Folder, the new project is the one named", async () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    expect(await h.storeReference(asTab(1), 'side.png', pngOf('side'))).toEqual({ ok: true, file: 'references/side.png' });
    // kept: the pictures stay in the folder they went to
    expect(h.pictureStateOf(asTab(1))).toEqual({ designPath: null, projectRoot: project });
    const saved = join(project, 'Saved.SoH');
    expect(await h.write(asTab(1), saved, bytes('one'), true, NO_COMPANION)).toMatchObject({ ok: true, path: saved });
    const other = join(base, 'other');
    mkdirSync(other);
    picks.push(other);
    await h.openFolderDialog(asTab(1));
    // the pictures are beside the file now, so the window's project is the one it names
    expect(h.pictureStateOf(asTab(1))).toEqual({ designPath: saved, projectRoot: other });
  });

  it('a path the window was not given is refused, and one open elsewhere focuses that window', async () => {
    const h = createHandlers(deps);
    const inside = join(project, 'In.SoH');
    addOne(h, 1, inside);
    addOne(h, 2);
    expect(await h.openPath(asTab(1), join(outside, 'Out.SoH'))).toMatchObject({ ok: false, cancelled: false });
    expect(await h.openPath(asTab(1), '../x.SoH')).toMatchObject({ ok: false, cancelled: false });
    expect(openedTabs).toEqual([]);
    const r = (await h.initialFile(asTab(1)))!;
    expect(r).toMatchObject({ ok: true, path: inside });
    settle(h, 1, r, true);
    // A path in the project open nowhere: a new tab in window 2 holds it.
    const two = join(project, 'Two.SoH');
    writeFileSync(two, 'two');
    expect(await h.openPath(asTab(2), two)).toEqual({ ok: false, cancelled: true, elsewhere: true });
    expect(openedTabs).toEqual([{ win: 2, file: two }]);
    expect(await h.openPath(asTab(2), inside)).toEqual({ ok: false, cancelled: true, elsewhere: true });
    expect(focused).toEqual([1]);
  });

  it('in the project the page may write designs only: foo.txt and a dot-folder are refused', async () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    const txt = join(project, 'foo.txt');
    expect(await h.write(asTab(1), txt, bytes('x'), true, NO_COMPANION)).toEqual({ ok: false, cancelled: false, message: TEXT.files.notAllowed(txt) });
    expect(existsSync(txt)).toBe(false);
    mkdirSync(join(project, '.ssh'));
    writeFileSync(join(project, '.ssh', 'x'), 'key');
    expect(await h.openPath(asTab(1), join(project, '.ssh', 'x'))).toMatchObject({ ok: false, cancelled: false });
  });

  it('Save As over a file open in another window is refused', async () => {
    const h = createHandlers(deps);
    const inside = join(project, 'In.SoH');
    addOne(h, 1, inside);
    addOne(h, 2);
    settle(h, 1, await h.initialFile(asTab(1)), true);
    saveTargets.push(inside);
    expect(await h.saveAsDialog(asTab(2), 'In.SoH', bytes('x'), NO_COMPANION)).toMatchObject({ ok: false, cancelled: false });
    expect(readFileSync(inside, 'utf8')).toBe('in');
  });

  it('a new window takes the project of the window that opened it, else the last project', async () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    expect(h.grantsOf(asTab(1)).project).toBe(project);
    const other = join(base, 'other');
    mkdirSync(other);
    picks.push(other);
    const info = await h.openFolderDialog(asTab(1));
    expect(info).toMatchObject({ root: other, designs: [] });
    // Only main records the last and recent projects, from the folder the user picked.
    expect(settings.read().lastProject).toBe(other);
    expect(settings.read().recentProjects[0]).toBe(other);
    addOne(h, 2, null, 1);
    expect(h.grantsOf(asTab(2)).project).toBe(other);
  });

  it('open in new window checks the path, then grants it to the new window', async () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    await h.openInNewWindow(asTab(1), join(outside, 'Out.SoH'));
    expect(created).toEqual([]);
    const inside = join(project, 'In.SoH');
    await h.openInNewWindow(asTab(1), inside);
    expect(created).toEqual([{ file: inside, from: 1 }]);
    addOne(h, 10, inside, 1);
    const first = await h.initialFile(asTab(10));
    expect(first).toMatchObject({ ok: true, path: inside });
    settle(h, 10, first, true);
    expect(await h.initialFile(asTab(1))).toBeNull();
  });

  it('a save that fails names the design and the reason, never the temporary file', async () => {
    deps.newGuard = () =>
      new FileGuard({
        watch: noWatch,
        atomic: {
          platform: 'win32',
          wait: async () => undefined,
          rename: async (from) => {
            throw Object.assign(new Error(`EPERM: operation not permitted, rename '${from}'`), { code: 'EPERM' });
          },
        },
      });
    deps.platform = 'win32';
    const h = createHandlers(deps);
    addOne(h, 1);
    const inside = join(project, 'In.SoH');
    const r = await h.write(asTab(1), inside, bytes('x'), true, NO_COMPANION);
    expect(r.ok).toBe(false);
    const message = (r as { message?: string }).message ?? '';
    expect(message).toContain(inside);
    expect(message).not.toContain('drydock-tmp');
    expect(message).toContain(TEXT.save.busy);
  });

  describe('a failed save says why', () => {
    const fail = (code: string, what = 'rename'): NodeJS.ErrnoException =>
      Object.assign(new Error(`${code}: ${code === 'EIO' ? 'i/o error' : 'operation not permitted'}, ${what} 'somewhere'`), {
        code,
      });
    const messageOf = async (atomic: ConstructorParameters<typeof FileGuard>[0], platform: NodeJS.Platform) => {
      deps.newGuard = () => new FileGuard({ watch: noWatch, ...atomic });
      deps.platform = platform;
      // A fresh app each time: its own tab model.
      tabs = deps.tabs = new TabModel();
      const h = createHandlers(deps);
      addOne(h, 1);
      const r = await h.write(asTab(1), join(project, 'In.SoH'), bytes('x'), true, NO_COMPANION);
      expect(r.ok).toBe(false);
      const m = (r as { message?: string }).message ?? '';
      expect(m).not.toContain('drydock-tmp');
      return m;
    };
    const noWait = async (): Promise<void> => undefined;
    /** The whole message of a failed save of In.SoH, with its reason. */
    const saying = (reason: string): string => TEXT.save.failed(join(project, 'In.SoH'), reason);

    it('a read-only file, on every system', async () => {
      const file = join(project, 'In.SoH');
      chmodSync(file, 0o444);
      try {
        const m = await messageOf({ atomic: { wait: noWait } }, process.platform);
        expect(m).toBe(saying(TEXT.save.readOnly));
        expect(readFileSync(file, 'utf8')).toBe('in');
      } finally {
        chmodSync(file, 0o644);
      }
    });

    it('a folder that refuses the temporary file (Windows EPERM)', async () => {
      const m = await messageOf(
        {
          atomic: {
            platform: 'win32',
            wait: noWait,
            fs: {
              open: async () => {
                throw fail('EPERM', 'open');
              },
            },
          },
        },
        'win32',
      );
      expect(m).toBe(saying(TEXT.save.folderWindows(project)));
    });

    it('EBUSY: another program has it', async () => {
      const m = await messageOf(
        { atomic: { platform: 'win32', wait: noWait, rename: async () => { throw fail('EBUSY'); } } },
        'win32',
      );
      expect(m).toBe(saying(TEXT.save.busy));
    });

    it('EPERM on the rename after the retries: read-only if the file became so, the folder if it refuses', async () => {
      const refuseAfterFirst = (refused: (p: string) => boolean) => {
        let calls = 0;
        return async (p: string) => {
          calls += 1;
          if (calls > 1 && refused(p)) throw fail('EPERM', 'access');
        };
      };
      const stuck = async (): Promise<void> => {
        throw fail('EPERM');
      };
      const file = join(project, 'In.SoH');
      const readOnly = await messageOf(
        { atomic: { platform: 'win32', wait: noWait, rename: stuck, fs: { access: refuseAfterFirst((p) => p === file) } } },
        'win32',
      );
      expect(readOnly).toBe(saying(TEXT.save.readOnly));
      const folder = await messageOf(
        {
          atomic: { platform: 'win32', wait: noWait, rename: stuck, fs: { access: refuseAfterFirst((p) => p === project) } },
        },
        'win32',
      );
      expect(folder).toBe(saying(TEXT.save.folderWindows(project)));
    });

    it("on Linux a refused rename is the folder's doing", async () => {
      const m = await messageOf(
        { atomic: { platform: 'linux', wait: noWait, rename: async () => { throw fail('EACCES'); } } },
        'linux',
      );
      expect(m).toBe(saying(TEXT.save.folder(project)));
    });

    it("anything else: the system's own words, without its paths", async () => {
      const m = await messageOf({ atomic: { platform: 'win32', wait: noWait, rename: async () => { throw fail('EIO'); } } }, 'win32');
      expect(m).toBe(saying(TEXT.save.system('i/o error')));
      expect(m).not.toContain('somewhere');
    });
  });

  it("a crashed page's model menu state is dropped and the menu told, until the reloaded page sends its own", async () => {
    const told: number[] = [];
    const h = createHandlers({ ...deps, documentChanged: (id) => told.push(id) });
    addOne(h, 1);
    addOne(h, 2);
    h.setModelState(asTab(1), { mode: 'edit', parts: 1, picked: 4, linked: false });
    h.setModelState(asTab(2), { mode: 'object', parts: 2, picked: 0, linked: false });
    told.length = 0;
    await h.pageGone(asTab(1));
    expect(h.modelOf(asTab(1))).toBeNull();
    expect(h.modelOf(asTab(2))).toEqual({ mode: 'object', parts: 2, picked: 0, linked: false });
    expect(told).toEqual([1]);
    // The reloaded page's first state, even if equal to the old one, is taken.
    h.setModelState(asTab(1), { mode: 'edit', parts: 1, picked: 4, linked: false });
    expect(h.modelOf(asTab(1))).toEqual({ mode: 'edit', parts: 1, picked: 4, linked: false });
  });

  it("each window's model menu state is kept apart from its document state, and anything malformed is refused", () => {
    const told: number[] = [];
    const h = createHandlers({ ...deps, documentChanged: (id) => told.push(id) });
    addOne(h, 1);
    addOne(h, 2);
    expect(h.modelOf(asTab(1))).toBeNull();
    h.setModelState(asTab(1), { mode: 'edit', parts: 1, picked: 4, linked: false });
    expect(h.modelOf(asTab(1))).toEqual({ mode: 'edit', parts: 1, picked: 4, linked: false });
    expect(h.modelOf(asTab(2))).toBeNull();
    expect(told).toEqual([1]);
    // The same state again changes nothing, so the menu isn't rebuilt.
    h.setModelState(asTab(1), { mode: 'edit', parts: 1, picked: 4, linked: false });
    expect(told).toEqual([1]);
    // The title and the document state are untouched.
    expect(titles.has(1)).toBe(false);
    expect(h.documentOf(asTab(1))).toBeNull();
    for (const bad of [
      null, 'edit', [], {}, { mode: 'sculpt', parts: 0, picked: 0, linked: false }, { mode: 'edit', parts: -1, picked: 0, linked: false },
      { mode: 'edit', parts: 1.5, picked: 0, linked: false }, { mode: 'edit', parts: 1, picked: Infinity, linked: false },
      { mode: 'edit', parts: 1, picked: '2', linked: false }, { mode: 'object', parts: 1, picked: 0, linked: 'no' },
      { mode: 'object', parts: 1, picked: 0 }, { mode: 'object', parts: 2 ** 40, picked: 0, linked: false },
    ]) {
      h.setModelState(asTab(1), bad);
      expect(h.modelOf(asTab(1)), JSON.stringify(bad)).toEqual({ mode: 'edit', parts: 1, picked: 4, linked: false });
    }
    // Extra fields are dropped; mode null (another tab) is kept.
    h.setModelState(asTab(1), { mode: null, parts: 0, picked: 0, linked: false, extra: 'x' });
    expect(h.modelOf(asTab(1))).toEqual({ mode: null, parts: 0, picked: 0, linked: false });
    expect(told).toEqual([1, 1]);
  });

  it("a tab's door state reaches the menu built for it: door 'leaves' enables Make Door, and a malformed one reads as none", () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    addOne(h, 2);
    const makeOn = (id: number): boolean | undefined => {
      const door = menuTemplate({ platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip: false, model: h.modelOf(asTab(id)) })
        .find((m) => m.label === TEXT.menu.movingParts)!.submenu as MenuItemConstructorOptions[];
      return door.find((i) => i.label === TEXT.actions['door.make'])!.enabled;
    };
    h.setModelState(asTab(1), { mode: 'object', parts: 1, picked: 0, linked: false, door: 'leaves' });
    h.setModelState(asTab(2), { mode: 'object', parts: 1, picked: 0, linked: false, door: 'door' });
    expect(h.modelOf(asTab(1))).toEqual({ mode: 'object', parts: 1, picked: 0, linked: false, door: 'leaves' });
    expect(makeOn(1)).toBe(true);
    expect(makeOn(2)).toBe(false);
    for (const bad of ['open', 3, null, ['leaves'], { kind: 'leaves' }]) {
      h.setModelState(asTab(1), { mode: 'object', parts: 1, picked: 0, linked: false, door: bad });
      expect(h.modelOf(asTab(1)), JSON.stringify(bad)).toEqual({ mode: 'object', parts: 1, picked: 0, linked: false });
      expect(makeOn(1), JSON.stringify(bad)).toBe(false);
    }
  });

  it("a tab's prop state reaches the menu built for it: a library with parts enables Object › Prop, and a malformed one reads as neither (prop library plan, Task 9)", () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    addOne(h, 2);
    const makeOn = (id: number): boolean | undefined => {
      const object = menuTemplate({ platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip: false, model: h.modelOf(asTab(id)) })
        .find((m) => m.label === TEXT.menu.object)!.submenu as MenuItemConstructorOptions[];
      const prop = object.find((m) => m.label === TEXT.menu.prop)!.submenu as MenuItemConstructorOptions[];
      return prop.find((i) => i.label === TEXT.actions['prop.make'])!.enabled;
    };
    const base = { mode: 'object', parts: 1, picked: 0, linked: false } as const;
    const lib = { ...NO_PROPS, library: true, canMake: true };
    h.setModelState(asTab(1), { ...base, props: lib });
    h.setModelState(asTab(2), { ...base, props: NO_PROPS });
    expect(h.modelOf(asTab(1))).toEqual({ ...base, props: lib });
    expect(makeOn(1)).toBe(true);
    expect(makeOn(2)).toBe(false);
    // The prop menu state is kept whole or not at all (prop library plan, Task 12): a field missing or not a yes or no drops it.
    for (const bad of ['yes', 3, null, [true, true], { library: true, canMake: true }, { ...lib, placed: 'yes' }, { ...lib, mixed: 1 }]) {
      h.setModelState(asTab(1), { ...base, props: bad });
      expect(h.modelOf(asTab(1)), JSON.stringify(bad)).toEqual(base);
      expect(makeOn(1), JSON.stringify(bad)).toBe(false);
    }
    // Extra fields inside are dropped.
    h.setModelState(asTab(1), { ...base, props: { ...lib, extra: 1 } });
    expect(h.modelOf(asTab(1))).toEqual({ ...base, props: lib });
  });

  it("a tab's prop menu state reaches the menu built for it: Make Local, Revert Overrides, a mixed Duplicate Linked and Open Prop Library gray as the page says (prop library plan, Task 12)", () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    const menu = (): { local: boolean | undefined; revert: boolean | undefined; dupLinked: boolean | undefined; open: boolean | undefined } => {
      const top = menuTemplate({ platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip: false, model: h.modelOf(asTab(1)) });
      const sub = (items: MenuItemConstructorOptions[] | undefined, label: string) => items?.find((m) => m.label === label)?.submenu as MenuItemConstructorOptions[] | undefined;
      const object = sub(top, TEXT.menu.object);
      const prop = sub(object, TEXT.menu.prop);
      const library = sub(sub(top, TEXT.menu.file), TEXT.menu.propLibrary);
      return {
        local: prop?.find((i) => i.label === TEXT.actions['prop.makeLocal'])?.enabled,
        revert: prop?.find((i) => i.label === TEXT.actions['prop.revert'])?.enabled,
        dupLinked: object?.find((i) => i.label === TEXT.menu.objectDuplicateLinked)?.enabled,
        open: library?.find((i) => i.label === TEXT.actions['library.open'])?.enabled,
      };
    };
    const base = { mode: 'object', parts: 2, picked: 0, linked: false } as const;
    // Before the page says, Open Prop Library is on.
    expect(menu().open).toBe(true);
    h.setModelState(asTab(1), { ...base, props: { ...NO_PROPS, placed: true, overridden: true, project: true } });
    expect(menu()).toEqual({ local: true, revert: true, dupLinked: true, open: true });
    h.setModelState(asTab(1), { ...base, props: { ...NO_PROPS, placed: true, mixed: true } });
    expect(menu()).toEqual({ local: true, revert: false, dupLinked: false, open: false });
    // Off the Model tab the Object menu goes; Open Prop Library still follows the project folder.
    h.setModelState(asTab(1), { mode: null, parts: 0, picked: 0, linked: false, props: { ...NO_PROPS, project: true } });
    expect(menu()).toEqual({ local: undefined, revert: undefined, dupLinked: undefined, open: true });
    h.setModelState(asTab(1), { mode: null, parts: 0, picked: 0, linked: false, props: NO_PROPS });
    expect(menu().open).toBe(false);
  });

  it("a tab's library state grays Add › Furniture, and not Add › Prop, in the menu built for that tab, with the one enabled rule (prop library plan, Task 10)", () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    addOne(h, 2);
    const on = (id: number, entry: 'add.furniture' | 'add.prop' = 'add.furniture'): boolean | undefined => {
      const add = menuTemplate({ platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip: false, model: h.modelOf(asTab(id)) })
        .find((m) => m.label === TEXT.menu.add)!.submenu as MenuItemConstructorOptions[];
      return add.find((i) => i.label === TEXT.actions[entry])!.enabled;
    };
    const base = { mode: 'object', parts: 0, picked: 0, linked: false } as const;
    h.setModelState(asTab(1), { ...base, props: { ...NO_PROPS, library: true } });
    h.setModelState(asTab(2), { ...base, props: NO_PROPS });
    // Prop's panel makes a prop of the selection there.
    expect([on(1), on(1, 'add.prop')]).toEqual([false, true]);
    expect(on(2)).toBe(true);
    // The same rule the page's action answers with.
    expect(addEntryAvailable('add.furniture', { library: true })).toBe(TEXT.props.noNesting);
    // A state with no props field reads as no library.
    h.setModelState(asTab(1), base);
    expect(on(1)).toBe(true);
  });

  it("closing a dirty tab asks; Save asks the page, Don't save closes, Cancel keeps it", async () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    h.setDocumentState(asTab(1), { path: null, name: 'Ship.SoH', dirty: false, undoLabel: null, redoLabel: null });
    expect(titles.get(1)).toBe(`Ship.SoH — ${TEXT.app.name}`);
    expect(await h.closeTabAttempt(asTab(1))).toBe('close');
    h.setDocumentState(asTab(1), { path: null, name: 'Ship.SoH', dirty: true, undoLabel: null, redoLabel: null });
    expect(titles.get(1)).toBe(`Ship.SoH • — ${TEXT.app.name}`);
    answers.push(2);
    expect(await h.closeTabAttempt(asTab(1))).toBe('keep');
    expect(asked[0]?.message).toBe(TEXT.closeAsk('Ship.SoH'));
    // Save: the page is asked to save, and the tab closes once it says it did.
    answers.push(0);
    const saving = h.closeTabAttempt(asTab(1));
    const request = await saveRequested(1);
    // A page that saved all of it says the design is clean before it answers.
    h.setDocumentState(asTab(1), { path: null, name: 'Ship.SoH', dirty: false, undoLabel: null, redoLabel: null });
    h.saveDone(asTab(1), request, true);
    expect(await saving).toBe('close');
    // Once answered, the tab closes without asking again.
    expect(h.mayCloseTabNow(asTab(1))).toBe(true);
    expect(await h.closeTabAttempt(asTab(1))).toBe('close');
    expect(asked.length).toBe(2);
    // Don't save, on another dirty tab.
    addOne(h, 2);
    h.setDocumentState(asTab(2), { path: null, name: 'Other.SoH', dirty: true, undoLabel: null, redoLabel: null });
    answers.push(1);
    expect(await h.closeTabAttempt(asTab(2))).toBe('close');
    expect(h.mayCloseTabNow(asTab(2))).toBe(true);
  });

  describe('a window with no tab', () => {
    /** Window `n` with no tab, as main makes it at start or after its last tab closed. */
    function emptyWin(h: Handlers, n: number): void {
      tabs.addWindow(asWin(n));
      h.addWindow(asWin(n), { from: null });
    }

    it('openDialogIn shows the open dialog over the empty window, starting in its project folder', async () => {
      const shown: { win: number | null; dir: string | null }[] = [];
      deps.dialogs.open = async (win, dir) => {
        shown.push({ win, dir });
        return picks.shift() ?? null;
      };
      const h = createHandlers(deps);
      emptyWin(h, 1);
      // Cancelled: nothing opens.
      await h.openDialogIn(asWin(1));
      expect(shown).toEqual([{ win: 1, dir: project }]);
      expect(openedTabs).toEqual([]);
      // A pick opens in a new tab of that window.
      picks.push(join(outside, 'Out.SoH'));
      await h.openDialogIn(asWin(1));
      expect(shown).toHaveLength(2);
      expect(openedTabs).toEqual([{ win: 1, file: join(outside, 'Out.SoH') }]);
      expect(focused).toEqual([]);
    });

    it("Open in New Window from the empty window: the dialog over it, in its project folder, and the new window takes that project", async () => {
      const shown: { win: number | null; dir: string | null }[] = [];
      deps.dialogs.open = async (win, dir) => {
        shown.push({ win, dir });
        return picks.shift() ?? null;
      };
      const h = createHandlers(deps);
      emptyWin(h, 1);
      // The window's project is the one it started on; the settings' last project moves on since.
      settings.update({ lastProject: outside });
      picks.push(join(project, 'In.SoH'));
      await h.openInNewWindowDialogIn(asWin(1));
      expect(shown).toEqual([{ win: 1, dir: project }]);
      expect(created).toEqual([{ file: join(project, 'In.SoH'), from: null, fromWin: 1 }]);
      // Main makes that window: its project is the opener window's, not the last project.
      tabs.addWindow(asWin(2));
      h.addWindow(asWin(2), { from: null, fromWin: asWin((created[0] as { fromWin?: number }).fromWin!) });
      expect(h.projectOf(asWin(2))).toBe(project);
      // Cancelled: no window.
      await h.openInNewWindowDialogIn(asWin(1));
      expect(created).toHaveLength(1);
    });

    it('openIn shows the tab that has the file, else adds a tab in the window', () => {
      const h = createHandlers(deps);
      emptyWin(h, 1);
      const inFile = join(project, 'In.SoH');
      addOne(h, 2, inFile);
      // Open in another window: that tab is shown, and nothing opens here.
      h.openIn(asWin(1), join(project, '.', 'In.SoH'));
      expect(focused).toEqual([2]);
      expect(openedTabs).toEqual([]);
      // Open nowhere: a new tab here.
      h.openIn(asWin(1), join(outside, 'Out.SoH'));
      expect(openedTabs).toEqual([{ win: 1, file: join(outside, 'Out.SoH') }]);
    });

    it('File › New Window is gone: the handlers have no newWindow (a second launch opens a new window instead)', () => {
      expect('newWindow' in createHandlers(deps)).toBe(false);
    });

    it('a window with no tab closes, and lets a quit go on, without a question', async () => {
      const h = createHandlers(deps);
      emptyWin(h, 1);
      expect(h.mayCloseWindowNow(asWin(1))).toBe(true);
      expect(await h.closeWindowAttempt(asWin(1), () => undefined)).toBe('close');
      expect(asked).toEqual([]);
    });
  });

  describe('closing a tab and File › New', () => {
    const file = (): string => join(project, 'In.SoH');
    /** Window 1 holding tab 10 on In.SoH. */
    function tab10(h: Handlers, dirty: boolean): void {
      tabs.addWindow(asWin(1));
      tabs.addTab(asWin(1), asTab(10));
      h.addWindow(asWin(1), { from: null });
      h.addTab(asTab(10), asWin(1), file());
      h.setDocumentState(asTab(10), { path: file(), name: 'In.SoH', dirty, undoLabel: null, redoLabel: null });
    }

    it("closing a dirty tab asks; Save waits for the page's save and closes only when it saved", async () => {
      const h = createHandlers(deps);
      tab10(h, true);
      answers.push(0);
      const first = h.closeTabAttempt(asTab(10));
      const t = await saveRequested(10);
      // An answer to another token, or one that isn't a yes or no, settles nothing.
      h.saveDone(asTab(10), t + 1000, true);
      h.saveDone(asTab(10), t, 'yes');
      h.saveDone(asTab(10), t, false);
      expect(await first).toBe('keep');
      expect(h.mayCloseTabNow(asTab(10))).toBe(false);
      answers.push(0);
      const second = h.closeTabAttempt(asTab(10));
      const t2 = await saveRequested(10, t);
      expect(t2).not.toBe(t);
      h.setDocumentState(asTab(10), { path: file(), name: 'In.SoH', dirty: false, undoLabel: null, redoLabel: null });
      h.saveDone(asTab(10), t2, true);
      expect(await second).toBe('close');
      expect(asked.map((q) => q.message)).toEqual([TEXT.closeAsk('In.SoH'), TEXT.closeAsk('In.SoH')]);
    });

    it('saveTab answers false when the tab goes before its page answers', async () => {
      const h = createHandlers(deps);
      tab10(h, true);
      const saving = h.saveTab(asTab(10));
      await saveRequested(10);
      h.removeTab(asTab(10));
      expect(await saving).toBe(false);
    });

    it("saveTab answers false when the tab's page crashes mid-save", async () => {
      const h = createHandlers(deps);
      tab10(h, true);
      const saving = h.saveTab(asTab(10));
      await saveRequested(10);
      await h.pageGone(asTab(10));
      expect(await saving).toBe(false);
    });

    it("File › New opens a tab in the tab's window", () => {
      const h = createHandlers(deps);
      tab10(h, false);
      expect(h.runAction(asTab(10), 'file.new')).toBe(true);
      expect(openedTabs).toEqual([{ win: 1, file: null }]);
      // Close is still main's; the page's own actions aren't.
      expect(h.runAction(asTab(10), 'file.save')).toBe(false);
      expect(openedTabs).toHaveLength(1);
    });

    it("Save to a page that stopped (a crash loop) can't hang the close: it keeps the tab at once, and Don't save still closes it", async () => {
      const h = createHandlers(deps);
      tab10(h, true);
      // The page crashed twice and wasn't loaded again: main says it can't answer.
      await h.pageGone(asTab(10));
      deps.windows.canAnswer = () => false;
      answers.push(0);
      expect(await h.closeTabAttempt(asTab(10))).toBe('keep');
      expect(sent.filter((m) => m.channel === CHANNELS.saveRequest)).toEqual([]);
      // The tab is alone in its window, so a box says it wasn't saved.
      expect(asked[1]!.message).toBe(TEXT.tabs.notSaved('In.SoH'));
      answers.push(1);
      expect(await h.closeTabAttempt(asTab(10))).toBe('close');
      expect(asked).toHaveLength(3);
    });

    it("Save on a tab whose page can't save says so: on the window's shown tab, or in a box when no tab can show it", async () => {
      const h = createHandlers(deps);
      tab10(h, true);
      // Alone in its window: no other tab's status bar can say it, so a box does, after the close question.
      deps.windows.canAnswer = (t) => t !== asTab(10);
      answers.push(0);
      expect(await h.closeTabAttempt(asTab(10))).toBe('keep');
      expect(asked).toHaveLength(2);
      expect(asked[1]).toEqual({ message: TEXT.tabs.notSaved('In.SoH'), buttons: [TEXT.buttons.ok], cancelId: 0 });
      // A second tab, shown: its status line says it, and no box shows.
      tabs.addTab(asWin(1), asTab(11));
      h.addTab(asTab(11), asWin(1), null);
      tabs.activate(asTab(11));
      answers.push(0);
      expect(await h.closeTabAttempt(asTab(10))).toBe('keep');
      expect(asked).toHaveLength(3);
      expect(sent.filter((m) => m.channel === CHANNELS.status)).toEqual([{ id: 11, channel: CHANNELS.status, payload: TEXT.tabs.notSaved('In.SoH') }]);
    });

    it("Save All in the window's question stops at a tab whose page can't save, and the shown tab's status line names it", async () => {
      const h = createHandlers(deps);
      tab10(h, true);
      tabs.addTab(asWin(1), asTab(11));
      h.addTab(asTab(11), asWin(1), null);
      h.setDocumentState(asTab(11), { path: null, name: 'Other', dirty: true, undoLabel: null, redoLabel: null });
      deps.windows.canAnswer = (t) => t !== asTab(10);
      const shown: TabId[] = [];
      deps.windows.show = (t) => {
        shown.push(t);
        tabs.activate(t);
      };
      answers.push(0);
      expect(await h.closeWindowAttempt(asWin(1), (t) => deps.windows.show!(t))).toBe('keep');
      expect(sent.filter((m) => m.channel === CHANNELS.saveRequest)).toEqual([]);
      // Tab 10 was shown to be saved; the word goes to tab 11, shown again so it is read.
      expect(shown).toEqual([10, 11]);
      expect(sent.filter((m) => m.channel === CHANNELS.status)).toEqual([{ id: 11, channel: CHANNELS.status, payload: TEXT.tabs.notSaved('In.SoH') }]);
    });

    it('Save to a page still loading keeps the tab at once, and the next close asks again', async () => {
      let loading = true;
      deps.windows.canAnswer = () => !loading;
      const h = createHandlers(deps);
      tab10(h, true);
      answers.push(0);
      expect(await h.closeTabAttempt(asTab(10))).toBe('keep');
      expect(sent.filter((m) => m.channel === CHANNELS.saveRequest)).toEqual([]);
      // Loaded: the same Save now reaches the page and closes once it saved.
      loading = false;
      answers.push(0);
      const closing = h.closeTabAttempt(asTab(10));
      const token = await saveRequested(10);
      h.setDocumentState(asTab(10), { path: file(), name: 'In.SoH', dirty: false, undoLabel: null, redoLabel: null });
      h.saveDone(asTab(10), token, true);
      expect(await closing).toBe('close');
      // The question, the box saying the first Save didn't happen, the question again.
      expect(asked.map((q) => q.message)).toEqual([TEXT.closeAsk('In.SoH'), TEXT.tabs.notSaved('In.SoH'), TEXT.closeAsk('In.SoH')]);
    });

    it('a clean tab closes without a question', async () => {
      const h = createHandlers(deps);
      tab10(h, false);
      expect(h.mayCloseTabNow(asTab(10))).toBe(true);
      expect(await h.closeTabAttempt(asTab(10))).toBe('close');
      expect(asked).toEqual([]);
      expect(sent.filter((m) => m.channel === CHANNELS.saveRequest)).toEqual([]);
    });
  });

  it('a file the window opened stays writable for it after Open Folder, and for no other window', async () => {
    const h = createHandlers(deps);
    const inside = join(project, 'In.SoH');
    addOne(h, 1, inside);
    addOne(h, 2);
    const r = (await h.initialFile(asTab(1)))!;
    expect(r).toMatchObject({ ok: true, path: inside });
    settle(h, 1, r, true);
    const other = join(base, 'other');
    mkdirSync(other);
    picks.push(other);
    await h.openFolderDialog(asTab(1));
    expect(await h.write(asTab(1), inside, bytes('edited'), false, NO_COMPANION)).toEqual({ ok: true, path: inside, notes: [] });
    expect(readFileSync(inside, 'utf8')).toBe('edited');
    // Window 2 never opened it; once its project moves away too, its write there is refused.
    picks.push(other);
    await h.openFolderDialog(asTab(2));
    expect(await h.write(asTab(2), inside, bytes('nope'), true, NO_COMPANION)).toMatchObject({ ok: false, cancelled: false });
    expect(readFileSync(inside, 'utf8')).toBe('edited');
  });

  it('a file the window saved stays writable for it after Open Folder', async () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    const target = join(project, 'Fresh.SoH');
    expect(await h.write(asTab(1), target, bytes('one'), true, NO_COMPANION)).toEqual({ ok: true, path: target, notes: [] });
    const other = join(base, 'other');
    mkdirSync(other);
    picks.push(other);
    await h.openFolderDialog(asTab(1));
    expect(await h.write(asTab(1), target, bytes('two'), false, NO_COMPANION)).toEqual({ ok: true, path: target, notes: [] });
    expect(readFileSync(target, 'utf8')).toBe('two');
  });

  it("the user's picks (open dialog, Save As, Open Folder) and the window's project reach Claude's file rule and the worker", async () => {
    const told: { id: number; root: string | null; allow: string[] }[] = [];
    deps.windowFiles = (id, grants) =>
      new WindowFiles({
        tellWorker: (root, allow) => void told.push({ id, root, allow: [...allow] }),
        grant: (f) => grants.grantFile(f),
      });
    const h = createHandlers(deps);
    addOne(h, 1);
    // A new window is on the last project, and the worker hears so.
    expect(told.at(-1)).toEqual({ id: 1, root: project, allow: [] });
    expect(h.filesOf(asTab(1)).base).toBe(project);
    const out = join(outside, 'Out.SoH');
    picks.push(out);
    // The pick opens in a new tab of window 1 (tab 3, as main makes it), which reads it as its start file.
    expect(await h.openDialog(asTab(1))).toEqual({ ok: false, cancelled: true, elsewhere: true });
    expect(openedTabs).toEqual([{ win: 1, file: out }]);
    tabs.addTab(asWin(1), asTab(3));
    h.addTab(asTab(3), asWin(1), out);
    const opened = await h.initialFile(asTab(3));
    // Not before the page took it.
    expect(told.at(-1)).toEqual({ id: 3, root: project, allow: [] });
    settle(h, 3, opened, true);
    expect(told.at(-1)).toEqual({ id: 3, root: project, allow: [out] });
    expect(() => h.filesOf(asTab(3)).files.check(out)).not.toThrow();
    // The tab whose dialog picked it is told of no file, and neither its rule nor its grants allow it.
    expect(told.filter((t) => t.id === 1).every((t) => t.allow.length === 0)).toBe(true);
    expect(() => h.filesOf(asTab(1)).files.check(out)).toThrow();
    expect(await h.grantsOf(asTab(1)).mayRead(out)).toBe(false);
    const target = join(outside, 'New.SoH');
    saveTargets.push(target);
    expect(await h.saveAsDialog(asTab(3), 'New.SoH', bytes('one'), NO_COMPANION)).toMatchObject({ ok: true });
    expect(told.at(-1)!.allow).toEqual([out, target]);
    const other = join(base, 'other');
    mkdirSync(other);
    picks.push(other);
    await h.openFolderDialog(asTab(3));
    expect(told.find((t) => t.id === 3 && t.root === other)).toEqual({ id: 3, root: other, allow: [out, target] });
    // The grants and Claude's rule agree: the picks are allowed in both.
    expect(await h.grantsOf(asTab(3)).mayWrite(target)).toBe(true);
    expect(() => h.filesOf(asTab(3)).files.check(target)).not.toThrow();
  });

  it("Claude's open from a tab, and from a window with no tab, grants the file to the new tab only", async () => {
    // Main hands Claude's open_design to openTab with the file (main.ts claudeTabs), and the new tab reads it as its
    // start file, as a pick does. The tab Claude was called from, and every other tab, are granted nothing.
    const told: { id: number; root: string | null; allow: string[] }[] = [];
    deps.windowFiles = (id, grants) =>
      new WindowFiles({
        tellWorker: (root, allow) => void told.push({ id, root, allow: [...allow] }),
        grant: (f) => grants.grantFile(f),
      });
    const h = createHandlers(deps);
    addOne(h, 1);
    const out = join(outside, 'Out.SoH');
    // From tab 1: tab 3 in window 1.
    tabs.addTab(asWin(1), asTab(3));
    h.addTab(asTab(3), asWin(1), out);
    settle(h, 3, await h.initialFile(asTab(3)), true);
    expect(await h.grantsOf(asTab(3)).mayRead(out)).toBe(true);
    expect(await h.grantsOf(asTab(1)).mayRead(out)).toBe(false);
    expect(() => h.filesOf(asTab(1)).files.check(out)).toThrow();
    // From window 4, with no tab: tab 5 there. Tab 1 still has nothing, and a second file opened there reaches no one else.
    const two = join(outside, 'Two.SoH');
    writeFileSync(two, 'two');
    tabs.addWindow(asWin(4));
    h.addWindow(asWin(4), { from: null });
    tabs.addTab(asWin(4), asTab(5));
    h.addTab(asTab(5), asWin(4), two);
    settle(h, 5, await h.initialFile(asTab(5)), true);
    expect(await h.grantsOf(asTab(5)).mayRead(two)).toBe(true);
    expect(await h.grantsOf(asTab(5)).mayRead(out)).toBe(false);
    for (const t of [1, 3]) expect(await h.grantsOf(asTab(t)).mayRead(two)).toBe(false);
    expect(told.filter((t) => t.id === 1).every((t) => t.allow.length === 0)).toBe(true);
  });

  it("file.close goes to the tab's close, so a dirty tab gets its question", async () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    h.setDocumentState(asTab(1), { path: null, name: 'Ship.SoH', dirty: true, undoLabel: null, redoLabel: null });
    expect(h.runAction(asTab(1), 'file.close')).toBe(true);
    expect(closed).toEqual([1]);
    // A plain close: the tab is not marked as answered, so the question still runs.
    expect(h.mayCloseTabNow(asTab(1))).toBe(false);
    answers.push(2);
    expect(await h.closeTabAttempt(asTab(1))).toBe('keep');
    expect(asked[0]?.message).toBe(TEXT.closeAsk('Ship.SoH'));
    // Other actions are the page's.
    expect(h.runAction(asTab(1), 'file.save')).toBe(false);
    expect(closed).toEqual([1]);
  });

  describe('main moves a window to a file only once the page has loaded it', () => {
    let guards: FileGuard[];
    let A: string;
    let bad: string;
    beforeEach(() => {
      guards = [];
      deps.newGuard = () => {
        const g = new FileGuard({ watch: noWatch });
        guards.push(g);
        return g;
      };
      A = join(project, 'In.SoH');
      bad = join(project, 'Bad.SoH');
      writeFileSync(bad, 'not a design');
    });

    it('a refused open leaves main on the file: the next save neither warns nor moves', async () => {
      const h = createHandlers(deps);
      addOne(h, 1, A);
      addOne(h, 2);
      settle(h, 1, await h.initialFile(asTab(1)), true);
      // A path the window wasn't given is refused by main, and the tab stays on A.
      expect(await h.openPath(asTab(1), join(outside, 'Out.SoH'))).toMatchObject({ ok: false, cancelled: false });
      expect(guards[0]!.path).toBe(A);
      // Another file goes to a new tab; only its own file again is read here (its own recovery copy too: see 'a tab's
      // own recovery copy refused by the page leaves main on its file').
      expect(await h.openPath(asTab(1), bad)).toEqual({ ok: false, cancelled: true, elsewhere: true });
      const r = await h.openPath(asTab(1), A);
      expect(r).toMatchObject({ ok: true, path: A });
      settle(h, 1, r, false); // core refused the bytes; the page keeps what it had
      expect(guards[0]!.path).toBe(A);
      // Ctrl+S on A: written, with no false "changed outside Drydock", and to A.
      expect(await h.write(asTab(1), A, bytes('edited'), false, NO_COMPANION)).toEqual({ ok: true, path: A, notes: [] });
      expect(readFileSync(A, 'utf8')).toBe('edited');
      expect(readFileSync(bad, 'utf8')).toBe('not a design');
      // A is still this window's: another window opening it is sent here. The refused file is no one's.
      expect(await h.openPath(asTab(2), A)).toEqual({ ok: false, cancelled: true, elsewhere: true });
      expect(focused).toEqual([1]);
      expect(await h.openPath(asTab(2), bad)).toEqual({ ok: false, cancelled: true, elsewhere: true });
      expect(openedTabs).toEqual([{ win: 1, file: bad }, { win: 2, file: bad }]);
    });

    it('a refused Reload keeps the old baseline, so the next save asks over the outside change', async () => {
      const h = createHandlers(deps);
      addOne(h, 1, A);
      settle(h, 1, await h.initialFile(asTab(1)), true);
      writeFileSync(A, 'half written by the game');
      const r = await h.reread(asTab(1));
      expect(r).toMatchObject({ ok: true, path: A });
      settle(h, 1, r, false);
      expect(await h.write(asTab(1), A, bytes('mine'), false, NO_COMPANION)).toEqual({ ok: false, changedOnDisk: true });
      expect(readFileSync(A, 'utf8')).toBe('half written by the game');
      // A Reload the page takes is the new baseline.
      writeFileSync(A, 'theirs');
      const again = await h.reread(asTab(1));
      settle(h, 1, again, true);
      expect(await h.write(asTab(1), A, bytes('mine'), false, NO_COMPANION)).toEqual({ ok: true, path: A, notes: [] });
    });

    it('two windows opening one file at once: the first adds a tab holding it, the second is sent to that tab', async () => {
      const h = createHandlers(deps);
      // Main makes the tab at once, as TabWindows.openTab does: the tab claims its file before anything else runs.
      deps.windows.openTab = (win, file) => {
        openedTabs.push({ win, file });
        const tab = asTab(30 + openedTabs.length);
        tabs.addTab(win, tab);
        h.addTab(tab, win, file);
        return tab;
      };
      addOne(h, 1);
      addOne(h, 2);
      const [r1, r2] = await Promise.all([h.openPath(asTab(1), A), h.openPath(asTab(2), A)]);
      expect([r1, r2]).toEqual([
        { ok: false, cancelled: true, elsewhere: true },
        { ok: false, cancelled: true, elsewhere: true },
      ]);
      // Exactly one tab was made for it; the other open showed that tab.
      expect(openedTabs).toHaveLength(1);
      const made = asTab(31);
      expect(focused).toEqual([made]);
      // Its page refuses it: the file is free again, and the next open adds a tab.
      settle(h, made, await h.initialFile(made), false);
      expect(await h.openPath(asTab(2), A)).toEqual({ ok: false, cancelled: true, elsewhere: true });
      expect(openedTabs).toHaveLength(2);
    });

    it("a refused file from the command line is no window's file", async () => {
      const h = createHandlers(deps);
      addOne(h, 10, bad);
      addOne(h, 2);
      const r = await h.initialFile(asTab(10));
      expect(r).toMatchObject({ ok: true, path: bad });
      settle(h, 10, r, false);
      expect(guards[0]!.path).toBeNull();
      // Free again: another window's open adds a tab holding it, and focuses no other.
      expect(await h.openPath(asTab(2), bad)).toEqual({ ok: false, cancelled: true, elsewhere: true });
      expect(openedTabs).toEqual([{ win: 2, file: bad }]);
      expect(focused).toEqual([]);
    });
  });

  describe('File > New lets go of the old file', () => {
    /** What the page tells main when it took New: through a cast, so these ran (and failed on assertions) before main had it. */
    const clear = (h: Handlers, id: number): void => {
      (h as unknown as { cleared?: (id: number) => void }).cleared?.(id);
    };
    let guards: FileGuard[];
    let active: string[];
    let A: string;
    beforeEach(() => {
      guards = [];
      active = [];
      deps.newGuard = () => {
        const g = new FileGuard({
          watch: (path) => {
            active.push(path);
            return () => void active.splice(active.indexOf(path), 1);
          },
        });
        guards.push(g);
        return g;
      };
      A = join(project, 'In.SoH');
    });

    it('no "changed outside" banner when the old file changes, and the watch is gone', async () => {
      const h = createHandlers(deps);
      addOne(h, 1, A);
      settle(h, 1, await h.initialFile(asTab(1)), true);
      expect(active).toEqual([A]);
      clear(h, 1);
      expect(guards[0]!.path).toBeNull();
      expect(active).toEqual([]);
      writeFileSync(A, 'changed by the game');
      await guards[0]!.recheck();
      expect(sent.filter((s) => s.channel === CHANNELS.disk)).toEqual([]);
    });

    it('another window can open the old file, and nothing is focused', async () => {
      const h = createHandlers(deps);
      addOne(h, 1, A);
      addOne(h, 2);
      settle(h, 1, await h.initialFile(asTab(1)), true);
      clear(h, 1);
      expect(await h.openPath(asTab(2), A)).toEqual({ ok: false, cancelled: true, elsewhere: true });
      expect(openedTabs).toEqual([{ win: 2, file: A }]);
      expect(focused).toEqual([]);
    });

    it('a read still waiting for its answer is dropped, so its late answer moves nothing', async () => {
      const h = createHandlers(deps);
      addOne(h, 1, A);
      addOne(h, 2);
      const r = (await h.initialFile(asTab(1)))!; // read, not yet answered
      clear(h, 1);
      settle(h, 1, r, true);
      expect(guards[0]!.path).toBeNull();
      expect(await h.openPath(asTab(2), A)).toEqual({ ok: false, cancelled: true, elsewhere: true });
      expect(openedTabs).toEqual([{ win: 2, file: A }]);
      expect(focused).toEqual([]);
    });

    it('without cleared (Cancel in the question) the window keeps its file', async () => {
      const h = createHandlers(deps);
      addOne(h, 1, A);
      addOne(h, 2);
      settle(h, 1, await h.initialFile(asTab(1)), true);
      expect(guards[0]!.path).toBe(A);
      expect(await h.openPath(asTab(2), A)).toEqual({ ok: false, cancelled: true, elsewhere: true });
      expect(focused).toEqual([1]);
    });
  });

  it('units go to every window', async () => {
    const h = createHandlers(deps);
    addOne(h, 1);
    addOne(h, 2);
    await h.setUnits('ft');
    expect(settings.read().units).toBe('ft');
    expect(sent.filter((s) => s.channel === CHANNELS.settings).map((s) => s.id)).toEqual([1, 2]);
    await expect(h.setUnits('yards' as never)).rejects.toThrow();
  });

  it('updateSettings reaches every window and the menu once', async () => {
    const changed: Settings[] = [];
    const h = createHandlers({ ...deps, settingsChanged: (s) => changed.push(s) });
    addOne(h, 1);
    addOne(h, 2);
    const keymap = [{ action: 'file.save', context: 'window' as const, chords: [{ code: 'F2' }] }];
    const back = await h.updateSettings({ keymap, emulate3Button: true });
    expect(back).toMatchObject({ keymap, emulate3Button: true, lastProject: project });
    expect(settings.read()).toEqual(back);
    const sends = sent.filter((s) => s.channel === CHANNELS.settings);
    expect(sends.map((s) => s.id)).toEqual([1, 2]);
    expect(sends.every((s) => (s.payload as Settings).emulate3Button === true)).toBe(true);
    expect(changed).toHaveLength(1);
    // A patch of the wrong shape changes nothing and reaches no window.
    await expect(h.updateSettings({ lastProject: '/x' } as never)).rejects.toThrow();
    await expect(h.updateSettings({ recentCount: 50 })).rejects.toThrow();
    expect(sent.filter((s) => s.channel === CHANNELS.settings)).toHaveLength(2);
    expect(changed).toHaveLength(1);
    expect(settings.read().lastProject).toBe(project);
  });

  it('a new window opens on the default project when there is one, else the last project', async () => {
    const other = join(base, 'other');
    mkdirSync(other);
    const h = createHandlers(deps);
    addOne(h, 1);
    expect(h.grantsOf(asTab(1)).project).toBe(project);
    settings.update({ defaultProject: other });
    addOne(h, 2);
    expect(h.grantsOf(asTab(2)).project).toBe(other);
    // A window opened from another keeps its opener's project.
    addOne(h, 3, null, 1);
    expect(h.grantsOf(asTab(3)).project).toBe(project);
    // The page can clear the default project; new windows go back to the last one.
    await h.updateSettings({ defaultProject: null });
    addOne(h, 4);
    expect(h.grantsOf(asTab(4)).project).toBe(project);
  });

  it("Preferences' Choose… sets the default project through main's folder dialog; a cancelled dialog leaves it", async () => {
    const other = join(base, 'other');
    mkdirSync(other);
    const changed: Settings[] = [];
    const h = createHandlers({ ...deps, settingsChanged: (s) => changed.push(s) });
    addOne(h, 1);
    // Cancelled: nothing saved, nothing sent
    expect((await h.pickDefaultProject(asWin(77))).defaultProject).toBeNull();
    expect(changed).toHaveLength(0);
    picks.push(other);
    const back = await h.pickDefaultProject(asWin(77));
    expect(back.defaultProject).toBe(other);
    expect(settings.read().defaultProject).toBe(other);
    expect(sent.filter((s) => s.channel === CHANNELS.settings).map((s) => s.id)).toEqual([1]);
    expect(changed).toHaveLength(1);
  });
});

describe('the Edit menu and the app clipboard', () => {
  /** Edit › Copy and Paste as the menu builds them for a window in `model`'s state with a clip held or not. */
  const items = (clip: boolean, model?: ModelMenuState | null) => {
    const edit = menuTemplate({ platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip, ...(model === undefined ? {} : { model }) })
      .find((m) => m.label === TEXT.menu.edit)!.submenu as MenuItemConstructorOptions[];
    return { copy: edit.find((i) => i.label === TEXT.menu.copy)!, paste: edit.find((i) => i.label === TEXT.menu.paste)! };
  };

  it('Edit › Paste is grayed with no clip and on with one', () => {
    const object = { mode: 'object', parts: 2, picked: 0, linked: false } as const;
    expect(items(false, object).paste.enabled).toBe(false);
    expect(items(true, object).paste.enabled).toBe(true);
    expect(items(true, object).copy.enabled).toBe(true);
    // Copy needs a selected part; edit mode has neither (they are object mode's, as Blender's).
    expect(items(true, { ...object, parts: 0 }).copy.enabled).toBe(false);
    expect(items(true, { ...object, mode: 'edit', picked: 3 }).copy.enabled).toBe(false);
    expect(items(true, { ...object, mode: 'edit', picked: 3 }).paste.enabled).toBe(false);
    // Off the Model tab (mode null) or before the page said, both are grayed, as the Object menu's actions are there.
    for (const model of [null, undefined, { ...object, mode: null }] as const) {
      expect(items(true, model).paste.enabled).toBe(false);
      expect(items(true, model).copy.enabled).toBe(false);
    }
  });
});

describe('the developer tools item', () => {
  it('the developer tools item calls devTools, with no role', () => {
    let called = 0;
    const view = menuTemplate({ platform: 'win32', dev: true, devTools: () => void called++, command: () => undefined, keymap: KEYMAP, clip: false })
      .find((m) => m.label === TEXT.menu.view)!.submenu as MenuItemConstructorOptions[];
    const item = view.find((i) => i.label === TEXT.menu.devTools)!;
    expect(item.role).toBeUndefined();
    (item.click as () => void)();
    expect(called).toBe(1);
  });
});

describe('the menu in a window with no tab', () => {
  it('menuTemplate with empty: true grays every item but New, Open, Open in New Window, Preferences, Units, Let Claude Code connect, Connect Claude Code, About Drydock and Quit (F1 is grayed: it needs a design page)', () => {
    const on: string[] = [];
    const off: string[] = [];
    const walk = (items: MenuItemConstructorOptions[], above: string): void => {
      for (const i of items) {
        if (i.type === 'separator') continue;
        const label = `${above}${String(i.label ?? i.role ?? '')}`;
        if (Array.isArray(i.submenu) && i.type !== 'radio') {
          walk(i.submenu, `${label} › `);
          continue;
        }
        (i.enabled === false ? off : on).push(label);
      }
    };
    walk(menuTemplate({ platform: 'win32', dev: true, devTools: () => undefined, command: () => undefined, keymap: KEYMAP, clip: true, empty: true }), '');
    const m = TEXT.menu;
    expect(on.sort()).toEqual(
      [
        `${m.file} › ${m.new}`,
        `${m.file} › ${m.open}`,
        `${m.file} › ${m.openInNewWindow}`,
        `${m.file} › ${m.quit}`,
        `${m.edit} › ${m.preferences}`,
        `${m.help} › ${m.connectClaude}`,
        `${m.help} › ${m.about}`,
        // What needs no design: the welcome page, the guide, the updater, and what helps when something went wrong.
        `${m.help} › ${TEXT.aiAssistant.menuPane}`,
        `${m.help} › ${TEXT.actions['help.welcome']}`,
        `${m.help} › ${TEXT.actions['help.guide']}`,
        `${m.help} › ${TEXT.actions['help.wiki']}`,
        `${m.help} › ${TEXT.actions['help.checkUpdates']}…`,
        `${m.help} › ${TEXT.actions['help.diagnostics']}…`,
        `${m.help} › ${TEXT.actions['help.logFolder']}`,
      ].sort(),
    );
    expect(off).toContain(`${m.help} › ${m.keys}`);
    expect(off).toContain(`${m.file} › ${m.close}`);
    expect(off).toContain(`${m.file} › ${m.save}`);
    expect(off).toContain(`${m.edit} › ${m.undo}`);
    expect(off).toContain(`${m.view} › ${m.devTools}`);
    // Without empty, New, Save and Close Tab are on as before.
    const file = menuTemplate({ platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip: false }).find((x) => x.label === m.file)!.submenu as MenuItemConstructorOptions[];
    for (const label of [m.new, m.save, m.close]) expect(file.find((i) => i.label === label)!.enabled).not.toBe(false);
  });
});
