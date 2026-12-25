// SPDX-License-Identifier: MIT
// Main's side of the prop library: library refs (relative paths, kept inside the allowed folders), reading, making and
// relocating the library file, the save notice every other tab hears, Save As rebasing the refs, and the clip's ref.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, sep } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { AppClipboard, clipFromPage, MAX_CLIP_BYTES } from '../src/main/app-clipboard';
import { FileGuard, type Watcher } from '../src/main/file-guard';
import { createHandlers, type HandlerDeps, type Handlers } from '../src/main/ipc-handlers';
import { LIBRARY_FILE, libraryBase, libraryPathFrom, rebaseRefs, refFor, resolveLibrary, strandedRefs } from '../src/main/prop-library';
import { SettingsStore } from '../src/main/settings';
import { asTab, asWin, TabModel } from '../src/main/tabs';
import { WindowRegistry } from '../src/main/windows';
import { CHANNELS, type ClipData } from '../src/shared/ipc';
import { TEXT } from '../src/shared/text';
import { DocumentSession } from '../src/renderer/document';
import { renamer } from './helpers/save-text';
import { FakeBridge } from './helpers/bridge';
import { loopDoc } from './helpers/loop-host';
import { sampleBytes } from './helpers/sample';
import { textInside } from './helpers/inside';

const noWatch: Watcher = () => () => undefined;
const LIB_ID = '6f1c1d2e-0000-4000-8000-000000000001';
const libraryBytes = (): Uint8Array => api.saveDesign(api.newDesign('spacecraft', 'Props'));
const libraryCompanion = (id = LIB_ID): string => api.writeCompanion({ ...api.EMPTY_COMPANION, library: { id, next: 1, props: {} } } as api.Companion);
/** A design's companion text placing nothing yet, with one library ref at `path`. */
const refCompanion = (path: string, id = LIB_ID): string =>
  `${JSON.stringify({ drydock: 1, props: { libraries: { 'lib-1': { path, id, cache: {} } }, placed: {} } }, null, 2)}\n`;

/** Writes a library design and its companion at `file`. */
function writeLibrary(file: string, companion: string | null = libraryCompanion()): void {
  writeFileSync(file, libraryBytes());
  if (companion !== null) writeFileSync(`${file.slice(0, -4)}.drydock.json`, companion);
}

/** A link at `link` to folder `target`: a junction on Windows (no rights needed), a symbolic link elsewhere; false when refused. */
function linkFolder(target: string, link: string): boolean {
  try {
    symlinkSync(target, link, process.platform === 'win32' ? 'junction' : 'dir');
    return true;
  } catch {
    return false;
  }
}

describe('library refs', () => {
  it('refFor and resolveLibrary: a sibling, a parent "..", a subfolder; a ref leading out of every allowed folder is outside', (ctx) => {
    // POSIX paths.
    expect(refFor('/p/ships', '/p/ships/Props.SoH', 'linux')).toBe('Props.SoH');
    expect(refFor('/p/ships', '/p/Props.SoH', 'linux')).toBe('../Props.SoH');
    expect(refFor('/p', '/p/lib/Props.SoH', 'linux')).toBe('lib/Props.SoH');
    // Windows paths: '/' between names, case aside, and no ref to another drive (no relative path reaches it).
    expect(refFor('C:\\p\\ships', 'c:\\P\\Props.SoH', 'win32')).toBe('../Props.SoH');
    expect(refFor('C:\\p', 'C:\\p\\lib\\Props.SoH', 'win32')).toBe('lib/Props.SoH');
    expect(refFor('C:\\p', 'D:\\p\\Props.SoH', 'win32')).toBeNull();
    expect(refFor('C:\\p', '\\\\host\\share\\Props.SoH', 'win32')).toBeNull();
    // A file name a ref can't hold (a backslash in a POSIX name) has no ref.
    expect(refFor('/p', '/p/a\\b.SoH', 'linux')).toBeNull();

    // The text rule, on both platforms.
    expect(libraryPathFrom('/p/ships', '../Props.SoH', ['/p'], 'linux')).toEqual({ path: '/p/Props.SoH' });
    expect(libraryPathFrom('/p/ships', 'lib/Props.SoH', ['/p'], 'linux')).toEqual({ path: '/p/ships/lib/Props.SoH' });
    expect(libraryPathFrom('/p/ships', '../../Props.SoH', ['/p'], 'linux')).toEqual({ problem: 'outside' });
    // A folder whose name starts with the allowed one's is another folder.
    expect(libraryPathFrom('/p', '../p2/Props.SoH', ['/p'], 'linux')).toEqual({ problem: 'outside' });
    // On Linux the case matters; on Windows it doesn't.
    expect(libraryPathFrom('/p/ships', '../Props.SoH', ['/P'], 'linux')).toEqual({ problem: 'outside' });
    expect(libraryPathFrom('c:\\proj\\ships', '../Props.SoH', ['C:\\Proj'], 'win32')).toEqual({ path: 'c:\\proj\\Props.SoH' });
    expect(libraryPathFrom('C:\\Proj', '../Proj2/Props.SoH', ['C:\\Proj'], 'win32')).toEqual({ problem: 'outside' });
    expect(libraryPathFrom('C:\\Proj\\ships', 'x/../../Props.SoH', ['C:\\Proj'], 'win32')).toEqual({ path: 'C:\\Proj\\Props.SoH' });
    // What a ref can't be: absolute, a drive, backslashes, a stream, not a design, empty names; on Windows a device name
    // or a name Windows would trim (a trailing dot or space).
    for (const bad of ['/etc/Props.SoH', 'C:/Props.SoH', '..\\Props.SoH', 'Props.SoH:x.SoH', 'Props.txt', '', './Props.SoH', 'a//Props.SoH', '//host/share/Props.SoH']) {
      expect(libraryPathFrom('/p', bad, ['/p'], 'linux'), bad).toEqual({ problem: 'bad' });
      expect(libraryPathFrom('C:\\p', bad, ['C:\\p'], 'win32'), bad).toEqual({ problem: 'bad' });
    }
    for (const bad of ['NUL.SoH', 'con/Props.SoH', 'x./Props.SoH', 'x /Props.SoH', 'a<b.SoH']) {
      expect(libraryPathFrom('C:\\p', bad, ['C:\\p'], 'win32'), bad).toEqual({ problem: 'bad' });
    }
    expect(libraryPathFrom('C:\\p', '../x/../p/Props.SoH', ['C:\\p'], 'win32')).toEqual({ path: 'C:\\p\\Props.SoH' });
    // No allowed folder: outside.
    expect(libraryPathFrom('/p', 'Props.SoH', [], 'linux')).toEqual({ problem: 'outside' });
    // A folder allowed alone (Relocate's pick): its own files, not the folders below it.
    expect(libraryPathFrom('/p', '../q/Props.SoH', [], 'linux', ['/q'])).toEqual({ path: '/q/Props.SoH' });
    expect(libraryPathFrom('/p', '../q/sub/Props.SoH', [], 'linux', ['/q'])).toEqual({ problem: 'outside' });
    expect(libraryPathFrom('C:\\p', '../Q/Props.SoH', [], 'win32', ['c:\\q'])).toEqual({ path: 'C:\\Q\\Props.SoH' });

    // On this system's disk: links are followed, so a link inside the project to a folder elsewhere is outside.
    const base = mkdtempSync(join(tmpdir(), 'drydock-lib-refs-'));
    try {
      const project = join(base, 'project');
      const elsewhere = join(base, 'elsewhere');
      mkdirSync(join(project, 'ships'), { recursive: true });
      mkdirSync(elsewhere);
      writeLibrary(join(project, LIBRARY_FILE));
      writeLibrary(join(elsewhere, LIBRARY_FILE));
      expect(resolveLibrary(join(project, 'ships'), '../Props.SoH', [project])).toEqual({ path: join(project, LIBRARY_FILE) });
      // A file not there yet is judged by its folder.
      expect(resolveLibrary(project, 'lib/Props.SoH', [project])).toEqual({ path: join(project, 'lib', LIBRARY_FILE) });
      expect(resolveLibrary(join(project, 'ships'), '../../elsewhere/Props.SoH', [project])).toEqual({ problem: 'outside' });
      expect(resolveLibrary(project, join(elsewhere, LIBRARY_FILE).split(sep).join('/'), [project])).toEqual({ problem: 'bad' });
      // An allowed folder elsewhere (picked with Relocate) lets it be read.
      expect(resolveLibrary(project, '../elsewhere/Props.SoH', [project, elsewhere])).toEqual({ path: join(elsewhere, LIBRARY_FILE) });
      expect(resolveLibrary(project, '../elsewhere/Props.SoH', [project], [elsewhere])).toEqual({ path: join(elsewhere, LIBRARY_FILE) });
      expect(resolveLibrary(project, '../elsewhere/sub/Props.SoH', [project], [elsewhere])).toEqual({ problem: 'outside' });
      if (process.platform === 'win32') {
        expect(resolveLibrary(project.toUpperCase(), '../Props.SoH', [join(project, 'ships')])).toEqual({ problem: 'outside' });
        expect(resolveLibrary(join(project, 'SHIPS'), '../PROPS.soh', [project.toLowerCase()])).toEqual({ path: join(project, 'PROPS.soh') });
      }
      if (!linkFolder(elsewhere, join(project, 'link'))) {
        console.warn('this system refused to make a folder link, so the link case was not checked');
        ctx.skip();
        return;
      }
      expect(resolveLibrary(project, 'link/Props.SoH', [project])).toEqual({ problem: 'outside' });
      // The link's target allowed as well: then it is in.
      expect(resolveLibrary(project, 'link/Props.SoH', [project, elsewhere])).toEqual({ path: join(project, 'link', LIBRARY_FILE) });
      // A link to a folder that isn't there leads nowhere that can be told: outside.
      if (linkFolder(join(base, 'gone'), join(project, 'dangling'))) {
        expect(resolveLibrary(project, 'dangling/Props.SoH', [project])).toEqual({ problem: 'outside' });
      }
    } finally {
      rmSync(base, { recursive: true, force: true });
    }
  });

  it('rebaseRefs from a design folder to a deeper one rewrites "Props.SoH" to "../Props.SoH" and leaves nothing else', () => {
    expect(rebaseRefs('/p', '/p/ships', ['Props.SoH'], 'linux')).toEqual({ 'Props.SoH': '../Props.SoH' });
    // Refs that lead to the same place from both folders, or can't be rebased, aren't listed.
    expect(rebaseRefs('/p/a', '/p/b', ['../Props.SoH', 'x.SoH'], 'linux')).toEqual({ 'x.SoH': '../a/x.SoH' });
    expect(rebaseRefs('/p', '/p', ['Props.SoH'], 'linux')).toEqual({});
    expect(rebaseRefs('C:\\p', 'D:\\q', ['Props.SoH'], 'win32')).toEqual({});
    expect(rebaseRefs('C:\\p', 'C:\\P\\Ships', ['Props.SoH', 'lib/Props.SoH'], 'win32')).toEqual({ 'Props.SoH': '../Props.SoH', 'lib/Props.SoH': '../lib/Props.SoH' });
    // A ref no companion could hold is left alone.
    expect(rebaseRefs('/p', '/p/ships', ['/abs/Props.SoH'], 'linux')).toEqual({});
    expect(libraryBase('/p/ships/A.SoH', '/p', 'linux')).toBe('/p/ships');
    expect(libraryBase(null, '/p', 'linux')).toBe('/p');
    expect(libraryBase(null, null, 'linux')).toBeNull();
    // The refs a move can't keep: none reaches the library from the new folder (another drive, or a folder name a ref
    // can't hold, as a colon on Linux). Each listed once, whichever list it came from.
    expect(strandedRefs('C:\\p', 'D:\\q', ['Props.SoH', 'lib/A.SoH', 'Props.SoH'], 'win32')).toEqual(['Props.SoH', 'lib/A.SoH']);
    expect(strandedRefs('/p/c:d/ships', '/p', ['../Lib.SoH', '../../Props.SoH'], 'linux')).toEqual(['../Lib.SoH']);
    expect(strandedRefs('/p', '/p/ships', ['Props.SoH', '/abs.SoH'], 'linux')).toEqual([]);
  });
});

describe('the library handlers', () => {
  let base: string;
  let project: string;
  let elsewhere: string;
  let picks: (string | null)[];
  let saveTargets: (string | null)[];
  let answers: number[];
  let asked: { message: string; buttons: string[] }[];
  let sent: { id: number; channel: string; payload: unknown }[];
  let openedTabs: { win: number; file: string | null }[];
  let focused: number[];
  let tabs: TabModel;
  let deps: HandlerDeps;

  beforeEach(() => {
    base = mkdtempSync(join(tmpdir(), 'drydock-lib-handlers-'));
    project = join(base, 'project');
    elsewhere = join(base, 'elsewhere');
    mkdirSync(join(project, 'ships'), { recursive: true });
    mkdirSync(elsewhere);
    picks = [];
    saveTargets = [];
    answers = [];
    asked = [];
    sent = [];
    openedTabs = [];
    focused = [];
    tabs = new TabModel();
    const settings = new SettingsStore(join(base, 'settings'));
    settings.update({ lastProject: project });
    deps = {
      settings,
      registry: new WindowRegistry(),
      tabs,
      platform: process.platform,
      documentsDir: () => base,
      newGuard: () => new FileGuard({ watch: noWatch }),
      clipboard: new AppClipboard(),
      dialogs: {
        open: async () => picks.shift() ?? null,
        openFolder: async () => picks.shift() ?? null,
        saveAs: async () => saveTargets.shift() ?? null,
        ask: async (_w, q) => {
          asked.push(q);
          return answers.shift() ?? q.cancelId;
        },
      },
      windows: {
        create: () => undefined,
        openTab: (win, file) => {
          openedTabs.push({ win, file });
          return asTab(99);
        },
        focusTab: (id) => focused.push(id),
        closeTab: () => undefined,
        setTitle: () => undefined,
        send: (id, channel, payload) => sent.push({ id, channel, payload }),
      },
    };
  });
  afterEach(() => rmSync(base, { recursive: true, force: true }));

  function addWin(h: Handlers, win: number): void {
    tabs.addWindow(asWin(win));
    h.addWindow(asWin(win), { from: null });
  }
  function addTabTo(h: Handlers, tab: number, win: number, file: string | null = null): void {
    tabs.addTab(asWin(win), asTab(tab));
    h.addTab(asTab(tab), asWin(win), file);
  }
  /**
   * Tab `tab` with `file` open, as an accepted read leaves it. The tab claims the file first, as a tab main makes for
   * an open claims its start file, so the read goes into this tab (a blank tab never takes another file).
   */
  async function openIn(h: Handlers, tab: number, file: string): Promise<void> {
    deps.registry.claim(asTab(tab), file);
    const r = await h.openPath(asTab(tab), file);
    if (!r.ok) throw new Error(`couldn't open ${file}: ${JSON.stringify(r)}`);
    h.opened(asTab(tab), r.token, true);
  }
  /** Every string in `v`, at any depth. */
  const stringsIn = (v: unknown): string[] =>
    typeof v === 'string' ? [v] : v && typeof v === 'object' ? Object.values(v).flatMap(stringsIn) : [];

  it("readLibrary(null) reads the window's project Props.SoH; with no project: noProject; no file: none; a plain design: notLibrary", async () => {
    const h = createHandlers(deps);
    addWin(h, 1);
    addTabTo(h, 10, 1);
    expect(await h.readLibrary(asTab(10), null)).toEqual({ ok: false, reason: 'none' });
    // A plain design at that name: no companion, or one without a library key.
    writeLibrary(join(project, LIBRARY_FILE), null);
    expect(await h.readLibrary(asTab(10), null)).toEqual({ ok: false, reason: 'notLibrary' });
    writeFileSync(join(project, 'Props.drydock.json'), api.writeCompanion(api.EMPTY_COMPANION));
    expect(await h.readLibrary(asTab(10), null)).toEqual({ ok: false, reason: 'notLibrary' });
    // A library header of the wrong shape can't be read, in core's words; it isn't missing.
    writeFileSync(join(project, 'Props.drydock.json'), JSON.stringify({ drydock: 1, library: { id: 5 } }));
    const bad = await h.readLibrary(asTab(10), null);
    expect(bad).toMatchObject({ ok: false, reason: 'unreadable', detail: expect.stringMatching(/prop library/) });
    // A companion that isn't JSON can't be read either.
    writeFileSync(join(project, 'Props.drydock.json'), '{ nope');
    expect(await h.readLibrary(asTab(10), null)).toMatchObject({ ok: false, reason: 'unreadable' });
    // The library: its ref from the tab's base (the project, for a design never saved), its bytes and companion text.
    writeLibrary(join(project, LIBRARY_FILE));
    const r = await h.readLibrary(asTab(10), null);
    expect(r).toEqual({ ok: true, ref: 'Props.SoH', bytes: new Uint8Array(libraryBytes()), companionText: libraryCompanion() });
    // A design in ships/ reads it as ../Props.SoH, by ref too; a ref to a file not there is missing.
    writeFileSync(join(project, 'ships', 'A.SoH'), libraryBytes());
    await openIn(h, 10, join(project, 'ships', 'A.SoH'));
    expect(await h.readLibrary(asTab(10), null)).toMatchObject({ ok: true, ref: '../Props.SoH' });
    expect(await h.readLibrary(asTab(10), '../Props.SoH')).toMatchObject({ ok: true, ref: '../Props.SoH' });
    expect(await h.readLibrary(asTab(10), 'Gone.SoH')).toEqual({ ok: false, reason: 'missing' });
    // Out of the project and the design's folder, or not a ref at all: outside, and nothing read.
    writeLibrary(join(elsewhere, LIBRARY_FILE));
    expect(await h.readLibrary(asTab(10), '../../elsewhere/Props.SoH')).toEqual({ ok: false, reason: 'outside' });
    expect(await h.readLibrary(asTab(10), join(elsewhere, LIBRARY_FILE))).toEqual({ ok: false, reason: 'outside' });
    expect(await h.readLibrary(asTab(10), 7 as unknown as string)).toEqual({ ok: false, reason: 'outside' });
    // No project and a design never saved: nothing to read from.
    deps.settings.update({ lastProject: null });
    addWin(h, 2);
    addTabTo(h, 20, 2);
    expect(await h.readLibrary(asTab(20), null)).toEqual({ ok: false, reason: 'noProject' });
    expect(await h.readLibrary(asTab(20), 'Props.SoH')).toEqual({ ok: false, reason: 'noProject' });
  });

  it('readLibrary(null) says when the library is open in a tab with unsaved changes', async () => {
    const h = createHandlers(deps);
    addWin(h, 1);
    addTabTo(h, 10, 1);
    addTabTo(h, 11, 1);
    const lib = join(project, LIBRARY_FILE);
    writeLibrary(lib);
    await openIn(h, 11, lib);
    expect(await h.readLibrary(asTab(10), null)).not.toHaveProperty('unsaved');
    h.setDocumentState(asTab(11), { path: lib, name: LIBRARY_FILE, dirty: true, undoLabel: 'Make Prop', redoLabel: null });
    expect(await h.readLibrary(asTab(10), null)).toMatchObject({ ok: true, ref: 'Props.SoH', unsaved: true });
    h.setDocumentState(asTab(11), { path: lib, name: LIBRARY_FILE, dirty: false, undoLabel: null, redoLabel: null });
    expect(await h.readLibrary(asTab(10), null)).not.toHaveProperty('unsaved');
  });

  it("readLibrary(null) for a design whose folder has no ref to the project's library (another drive) says so, not outside", async (ctx) => {
    // A ref can't hold a backslash in a name on Linux or macOS: the one way to reach this on one disk. On Windows it
    // takes a second drive, so the case runs where the name can be made.
    if (process.platform === 'win32') {
      ctx.skip();
      return;
    }
    const odd = join(base, 'odd\\project');
    mkdirSync(odd);
    writeLibrary(join(odd, LIBRARY_FILE));
    deps.settings.update({ lastProject: odd });
    const h = createHandlers(deps);
    addWin(h, 1);
    // Tab 10 made for A.SoH, as main makes a tab for an open: A is its start file.
    const a = join(project, 'ships', 'A.SoH');
    writeFileSync(a, libraryBytes());
    addTabTo(h, 10, 1, a);
    const r = await h.initialFile(asTab(10));
    if (!r?.ok) throw new Error(`couldn't open A.SoH: ${JSON.stringify(r)}`);
    h.opened(asTab(10), r.token, true);
    expect(await h.readLibrary(asTab(10), null)).toEqual({ ok: false, reason: 'otherDrive' });
  });

  it('a sent room writes nothing, and only the tab of the library takes it, once', async () => {
    const h = createHandlers(deps);
    addWin(h, 1);
    addTabTo(h, 10, 1);
    const file = join(project, LIBRARY_FILE);
    writeLibrary(file);
    const before = readFileSync(file);
    const room = { design: new Uint8Array([1]), companion: '{}', rooms: ['room-1'], name: 'Cabin', shared: [] };
    expect(await h.sendRoom(asTab(10), room)).toEqual({ ok: true });
    expect(await h.takeSentRoom(asTab(10))).toBeNull();
    expect(readFileSync(file)).toEqual(before);
  });

  it("two rooms sent before the library's tab takes the first both arrive; those for a library that can't be opened are let go, and said", async () => {
    const h = createHandlers(deps);
    addWin(h, 1);
    addTabTo(h, 10, 1);
    const file = join(project, LIBRARY_FILE);
    writeLibrary(file);
    const room = (name: string) => ({ design: new Uint8Array([1]), companion: '{}', rooms: ['room-1'], name, shared: [] });
    await h.sendRoom(asTab(10), room('Cabin'));
    await h.sendRoom(asTab(10), room('Galley'));
    addTabTo(h, 11, 1, file);
    const r = await h.initialFile(asTab(11));
    if (!r?.ok) throw new Error('the library did not open');
    h.opened(asTab(11), r.token, true);
    expect([(await h.takeSentRoom(asTab(11)))?.name, (await h.takeSentRoom(asTab(11)))?.name, await h.takeSentRoom(asTab(11))]).toEqual(['Cabin', 'Galley', null]);
    h.removeTab(asTab(11));
    await h.sendRoom(asTab(10), room('Bridge'));
    addTabTo(h, 12, 1, file);
    const again = await h.initialFile(asTab(12));
    if (!again?.ok) throw new Error('the library did not open');
    h.opened(asTab(12), again.token, false);
    h.opened(asTab(12), again.token, true);
    expect(await h.takeSentRoom(asTab(12))).toBeNull();
  });

  it("the ship's tab hears what became of each room it sent, by its name, also when the library's tab closes first", async () => {
    const h = createHandlers(deps);
    addWin(h, 1);
    addTabTo(h, 10, 1);
    const file = join(project, LIBRARY_FILE);
    writeLibrary(file);
    addTabTo(h, 11, 1);
    await openIn(h, 11, file);
    const take = async (name: string): Promise<number> => {
      await h.sendRoom(asTab(10), { design: new Uint8Array([1]), companion: '{}', rooms: ['room-1'], name, shared: [] });
      return (await h.takeSentRoom(asTab(11)))!.sent;
    };
    const told = (): unknown[] => sent.filter((m) => m.id === asTab(10) && m.channel === CHANNELS.status).map((m) => m.payload);
    const T = TEXT.interior.saved;
    const cabin = await take('Cabin');
    h.roomTaken(asTab(10), cabin, null); // only the tab that took it tells
    expect(told()).toEqual([]);
    h.roomTaken(asTab(11), cabin, 'the name is taken.');
    h.roomTaken(asTab(11), await take('Galley'), null);
    await take('Bridge');
    await h.sendRoom(asTab(10), { design: new Uint8Array([1]), companion: '{}', rooms: ['room-1'], name: 'Hold', shared: [] });
    h.removeTab(asTab(11));
    expect(told()).toEqual([T.refused('Cabin', 'the name is taken.'), T.nowInLibrary('Galley'), T.libraryClosed('Bridge'), T.notTaken('Hold')]);
  });

  it("createLibrary asks, writes both files with a library id, opens it in a tab; Cancel writes nothing; an existing file isn't overwritten", async () => {
    const h = createHandlers(deps);
    addWin(h, 1);
    addTabTo(h, 10, 1);
    addTabTo(h, 11, 1);
    const file = join(project, LIBRARY_FILE);
    // Cancel: nothing written.
    expect(await h.createLibrary(asTab(11))).toEqual({ ok: false, reason: 'cancelled' });
    expect(asked).toHaveLength(1);
    expect(asked[0]!.message).toBe(TEXT.props.createAsk('project'));
    expect(asked[0]!.buttons).toEqual([TEXT.props.create, TEXT.buttons.cancel]);
    expect(existsSync(file)).toBe(false);
    // Create: the file, a library id in the companion inside, and the library opened in a new tab.
    h.setDocumentState(asTab(11), { path: null, name: 'Untitled', dirty: true, undoLabel: 'Add', redoLabel: null });
    answers.push(0);
    expect(await h.createLibrary(asTab(11))).toEqual({ ok: true });
    expect(api.loadDesign(new Uint8Array(readFileSync(file))).parts).toHaveLength(0);
    const companion = textInside(file)!;
    const lib = api.libraryOf(api.readCompanion(companion).companion);
    expect(lib).toMatchObject({ next: 1, props: {} });
    expect(lib!.id).toMatch(/^[0-9a-f-]{36}$/);
    expect(openedTabs).toEqual([{ win: 1, file }]);
    // A tab holding a blank design gets a new tab too: the library always opens in a tab of its own.
    rmSync(file);
    answers.push(0);
    openedTabs.length = 0;
    expect(await h.createLibrary(asTab(10))).toEqual({ ok: true });
    expect(openedTabs).toEqual([{ win: 1, file }]);
    expect(deps.registry.pathOf(asTab(10))).toBeNull();
    // Already there: not written over, and no question.
    const before = readFileSync(file);
    asked.length = 0;
    const again = await h.createLibrary(asTab(11));
    expect(again.ok).toBe(false);
    expect(asked).toHaveLength(0);
    expect(readFileSync(file)).toEqual(before);
    rmSync(file);
    // openLibrary opens the project's library; with none there, none.
    expect(await h.openLibrary(asTab(11))).toEqual({ ok: false, reason: 'none' });
    writeLibrary(file);
    // From the blank tab: a new tab, never the blank tab itself.
    openedTabs.length = 0;
    expect(await h.openLibrary(asTab(10))).toEqual({ ok: true });
    expect(openedTabs).toEqual([{ win: 1, file }]);
    expect(deps.registry.pathOf(asTab(10))).toBeNull();
    // A tab showing the library already is brought forward, from another tab or from itself, with no new read.
    addTabTo(h, 12, 1);
    await openIn(h, 12, file);
    openedTabs.length = 0;
    expect(await h.openLibrary(asTab(11))).toEqual({ ok: true });
    expect(await h.openLibrary(asTab(12))).toEqual({ ok: true });
    expect(focused).toEqual([12, 12]);
    expect(openedTabs).toEqual([]);
    // No project: noProject, and no question.
    deps.settings.update({ lastProject: null });
    addWin(h, 2);
    addTabTo(h, 20, 2);
    asked.length = 0;
    expect(await h.createLibrary(asTab(20))).toEqual({ ok: false, reason: 'noProject' });
    expect(await h.openLibrary(asTab(20))).toEqual({ ok: false, reason: 'noProject' });
    expect(asked).toHaveLength(0);
  });

  it('a library save sends librarySaved with its library id to every other tab of every window; a plain save sends none', async () => {
    const h = createHandlers(deps);
    addWin(h, 1);
    addTabTo(h, 10, 1);
    addTabTo(h, 11, 1);
    addWin(h, 2);
    addTabTo(h, 20, 2);
    const file = join(project, LIBRARY_FILE);
    const saved = await h.write(asTab(10), file, libraryBytes(), false, { text: libraryCompanion(), overExisting: '{}', unreadable: false });
    expect(saved.ok).toBe(true);
    const notices = sent.filter((m) => m.channel === CHANNELS.librarySaved);
    expect(notices.map((m) => m.id).sort()).toEqual([11, 20]);
    expect(notices.every((m) => m.payload === LIB_ID)).toBe(true);
    sent.length = 0;
    await h.write(asTab(11), join(project, 'Plain.SoH'), libraryBytes(), false, { text: api.writeCompanion(api.EMPTY_COMPANION), overExisting: '{}', unreadable: false });
    await h.write(asTab(20), join(project, 'Bare.SoH'), libraryBytes(), false, { text: null, overExisting: '{}', unreadable: false });
    expect(sent.filter((m) => m.channel === CHANNELS.librarySaved)).toEqual([]);
  });

  it('Save As into another folder writes the rebased refs and answers libraryPaths', async () => {
    const names = renamer();
    const h = createHandlers({ ...deps, saveText: names.saveText });
    addWin(h, 1);
    addTabTo(h, 10, 1);
    writeLibrary(join(project, LIBRARY_FILE));
    // A design never saved counts as being in the project folder: its ref is Props.SoH.
    const companion = { text: refCompanion('Props.SoH'), overExisting: '{}', unreadable: false };
    saveTargets.push(join(project, 'ships', 'A.SoH'));
    const r = await h.saveAsDialog(asTab(10), 'A', libraryBytes(), names.of(companion));
    expect(r).toMatchObject({ ok: true, libraryPaths: { 'Props.SoH': '../Props.SoH' } });
    const written = JSON.parse(textInside(join(project, 'ships', 'A.SoH'))!) as { props: { libraries: Record<string, { path: string }> } };
    // The file may be shared, so it names a library outside its own folder by its file name alone.
    expect(written.props.libraries['lib-1']!.path).toBe('Props.SoH');
    // The tab reads its library at the new ref.
    expect(await h.readLibrary(asTab(10), '../Props.SoH')).toMatchObject({ ok: true, ref: '../Props.SoH' });
    // Saving again in the same folder rebases nothing.
    const same = await h.write(asTab(10), join(project, 'ships', 'A.SoH'), libraryBytes(), true, names.of({ text: refCompanion('../Props.SoH'), overExisting: '{}', unreadable: false }));
    expect(same.ok && 'libraryPaths' in same).toBe(false);
    // Back up a folder: ../Props.SoH becomes Props.SoH.
    saveTargets.push(join(project, 'B.SoH'));
    const back = await h.saveAsDialog(asTab(10), 'B', libraryBytes(), names.of({ text: refCompanion('../Props.SoH'), overExisting: '{}', unreadable: false }));
    expect(back).toMatchObject({ ok: true, libraryPaths: { '../Props.SoH': 'Props.SoH' } });
    expect(textInside(join(project, 'B.SoH'))).toContain('"path": "Props.SoH"');
    // A ref only in an undo or redo state (the page lists them with the save) is rebased too, though the text lacks it.
    saveTargets.push(join(project, 'ships', 'C.SoH'));
    const hist = await h.saveAsDialog(asTab(10), 'C', libraryBytes(), names.of({ text: api.writeCompanion(api.EMPTY_COMPANION), overExisting: '{}', unreadable: false, libraryRefs: ['Props.SoH', 'lib/Other.SoH'] }));
    expect(hist).toMatchObject({ ok: true, libraryPaths: { 'Props.SoH': '../Props.SoH', 'lib/Other.SoH': '../lib/Other.SoH' } });
    // A ref only in the history that can't be rebased gets its note too (a folder name a ref can't hold: POSIX only).
    if (process.platform !== 'win32') {
      mkdirSync(join(project, 'c:d'));
      saveTargets.push(join(project, 'c:d', 'E.SoH'));
      await h.saveAsDialog(asTab(10), 'E', libraryBytes(), { text: null, overExisting: '{}', unreadable: false });
      saveTargets.push(join(project, 'F.SoH'));
      const lost = await h.saveAsDialog(asTab(10), 'F', libraryBytes(), { text: null, overExisting: '{}', unreadable: false, libraryRefs: ['Here.SoH'] });
      expect(lost.ok && lost.notes).toContain(TEXT.props.notRebased('Here.SoH'));
      saveTargets.push(join(project, 'ships', 'C.SoH'));
      await h.saveAsDialog(asTab(10), 'C', libraryBytes(), { text: null, overExisting: '{}', unreadable: false });
    }
    // A malformed list is ignored, never trusted.
    saveTargets.push(join(project, 'D.SoH'));
    const junk = await h.saveAsDialog(asTab(10), 'D', libraryBytes(), { text: null, overExisting: '{}', unreadable: false, libraryRefs: [3] as unknown as string[] });
    expect(junk.ok && 'libraryPaths' in junk).toBe(false);
    // No absolute path is ever written into a companion.
    for (const f of ['ships/A.SoH', 'B.SoH']) expect(textInside(join(project, f))).not.toContain(base);
  });

  it('library paths the document refuses cost no more than themselves: the companion is written with everything else', async () => {
    const names = renamer();
    const h = createHandlers({ ...deps, saveText: async (id, w) => {
      if (Object.keys(w.libraryPaths).length) throw new Error('two libraries would have one path');
      return names.saveText(id, w);
    } });
    addWin(h, 1);
    addTabTo(h, 10, 1);
    mkdirSync(join(project, 'references'));
    writeFileSync(join(project, 'references', 'side.png'), 'ours');
    mkdirSync(join(project, 'ships', 'references'), { recursive: true });
    writeFileSync(join(project, 'ships', 'references', 'side.png'), 'theirs');
    const text = JSON.stringify({ ...(JSON.parse(refCompanion('Props.SoH')) as object), references: [{ id: 'ref-1', file: 'references/side.png' }] });
    saveTargets.push(join(project, 'ships', 'A.SoH'));
    const r = await h.saveAsDialog(asTab(10), 'A', libraryBytes(), names.of({ text, overExisting: '{}', unreadable: false }));
    expect(r).toMatchObject({ ok: true, renamed: { 'references/side.png': 'references/side 2.png' } });
    expect(r.ok && r.notes).toContain(TEXT.save.librariesKept('two libraries would have one path'));
    expect(r.ok && ('libraryPaths' in r || 'leftUnsaved' in r)).toBe(false);
    const written = textInside(join(project, 'ships', 'A.SoH'))!;
    expect([written.includes('references/side 2.png'), written.includes('"Props.SoH"')]).toEqual([true, true]);
  });

  it("a clip with props copied from a library tab pastes with a ref from the pasting tab's folder and no absolute path anywhere in what the page gets", async () => {
    const h = createHandlers(deps);
    addWin(h, 1);
    addTabTo(h, 10, 1);
    addTabTo(h, 11, 1);
    addWin(h, 2);
    addTabTo(h, 20, 2);
    const lib = join(project, LIBRARY_FILE);
    writeLibrary(lib);
    writeFileSync(join(project, 'ships', 'A.SoH'), libraryBytes());
    await openIn(h, 10, lib);
    await openIn(h, 11, join(project, 'ships', 'A.SoH'));
    const clip = { bytes: new Uint8Array([1, 2, 3]), parts: 2, from: 'Props', props: { keys: ['prop-1'], companion: libraryCompanion(), dirty: true, ref: '/etc/passwd' } };
    expect(await h.clipCopy(asTab(10), clip)).toBe(true);
    // The tab in ships/ gets ../Props.SoH; a design never saved in another window, the project's Props.SoH.
    const pasted = h.clipPaste(asTab(11));
    expect(pasted?.props).toEqual({ keys: ['prop-1'], companion: libraryCompanion(), dirty: true, ref: '../Props.SoH' });
    expect(pasted?.plainWhy).toBeUndefined();
    expect(h.clipPaste(asTab(20))?.props?.ref).toBe('Props.SoH');
    for (const t of [10, 11, 20]) for (const s of stringsIn(h.clipPaste(asTab(t)))) expect(s).not.toContain(base);
    // A design with no folder and a window with no project: the clip pastes plain, and says why.
    deps.settings.update({ lastProject: null });
    addWin(h, 3);
    addTabTo(h, 30, 3);
    expect(h.clipPaste(asTab(30))?.props).toBeUndefined();
    expect(h.clipPaste(asTab(30))?.parts).toBe(2);
    expect(h.clipPaste(asTab(30))?.plainWhy).toBe(TEXT.props.plainNoFolder);
    // A window on another project: linked, with a ref that tab can't read yet, and a note saying so.
    addWin(h, 4);
    addTabTo(h, 40, 4);
    picks.push(elsewhere);
    await h.openFolderDialog(asTab(40));
    const across = h.clipPaste(asTab(40));
    expect(across?.props?.ref).toBe('../project/Props.SoH');
    expect(across?.props?.note).toBe(TEXT.props.pastedOutside('../project/Props.SoH'));
    expect(h.clipPaste(asTab(11))?.props?.note).toBeUndefined();
    // A clip with props from a tab with no file, or from a design that isn't a library, keeps no props: a plain copy.
    expect(await h.clipCopy(asTab(20), clip)).toBe(true);
    expect(h.clipPaste(asTab(11))?.props).toBeUndefined();
    expect(h.clipPaste(asTab(11))?.plainWhy).toBeUndefined();
    expect(await h.clipCopy(asTab(11), clip)).toBe(true);
    expect(h.clipPaste(asTab(20))?.props).toBeUndefined();
    // A clip with no props pastes as it was copied.
    expect(await h.clipCopy(asTab(10), { bytes: new Uint8Array([4]), parts: 1, from: 'Props' })).toBe(true);
    expect(h.clipPaste(asTab(11))).toEqual({ bytes: new Uint8Array([4]), parts: 1, from: 'Props' });
    // Two quick copies: the later one is the clip, whichever finishes first.
    const first = h.clipCopy(asTab(10), clip);
    const second = h.clipCopy(asTab(10), { bytes: new Uint8Array([5]), parts: 1, from: 'Later' });
    await Promise.all([first, second]);
    expect(h.clipPaste(asTab(11))?.from).toBe('Later');
    // A library whose companion can't be read at copy time: the props go, with the reason carried to the paste.
    writeFileSync(join(project, 'Props.drydock.json'), JSON.stringify({ drydock: 1, library: { id: 5 } }));
    expect(await h.clipCopy(asTab(10), clip)).toBe(true);
    const unread = h.clipPaste(asTab(11));
    expect(unread?.props).toBeUndefined();
    expect(unread?.plainWhy).toMatch(/prop library/);
    expect(unread?.plainWhy).toContain('Props.SoH');
    // The page can't send a reason of its own.
    expect(clipFromPage({ bytes: new Uint8Array([1]), parts: 1, from: 'x', plainWhy: 'made up' })).toEqual({ bytes: new Uint8Array([1]), parts: 1, from: 'x' });
  });

  it('an untitled design keeps the folder its library refs are from when its window opens another folder, until it is saved or replaced', async () => {
    const names = renamer();
    const h = createHandlers({ ...deps, saveText: names.saveText });
    addWin(h, 1);
    addTabTo(h, 10, 1);
    addTabTo(h, 11, 1);
    writeLibrary(join(project, LIBRARY_FILE));
    writeLibrary(join(elsewhere, LIBRARY_FILE), libraryCompanion('other-id'));
    expect(await h.readLibrary(asTab(10), null)).toMatchObject({ ok: true, ref: 'Props.SoH' });
    picks.push(elsewhere);
    await h.openFolderDialog(asTab(10));
    // Tab 10 read its library from the first project: its refs stay from there.
    const kept = await h.readLibrary(asTab(10), 'Props.SoH');
    expect(kept).toMatchObject({ ok: true, ref: 'Props.SoH', companionText: libraryCompanion() });
    // Tab 11 never read one: it follows the window's project.
    expect(await h.readLibrary(asTab(11), null)).toMatchObject({ ok: true, ref: 'Props.SoH', companionText: libraryCompanion('other-id') });
    // Save As rebases from the folder the refs are from.
    saveTargets.push(join(elsewhere, 'S.SoH'));
    const saved = await h.saveAsDialog(asTab(10), 'S', libraryBytes(), names.of({ text: refCompanion('Props.SoH'), overExisting: '{}', unreadable: false }));
    expect(saved).toMatchObject({ ok: true, libraryPaths: { 'Props.SoH': '../project/Props.SoH' } });
    // New lets the folder go.
    h.cleared(asTab(10));
    expect(await h.readLibrary(asTab(10), 'Props.SoH')).toMatchObject({ ok: true, companionText: libraryCompanion('other-id') });
  });

  it("a library's companion is read only as a plain file: a folder or a link at its name can't be read", async (ctx) => {
    const h = createHandlers(deps);
    addWin(h, 1);
    addTabTo(h, 10, 1);
    writeLibrary(join(project, LIBRARY_FILE), null);
    mkdirSync(join(project, 'Props.drydock.json'));
    expect(await h.readLibrary(asTab(10), null)).toMatchObject({ ok: false, reason: 'unreadable', detail: TEXT.props.companionNotFile });
    rmSync(join(project, 'Props.drydock.json'), { recursive: true });
    writeFileSync(join(elsewhere, 'real.json'), libraryCompanion());
    try {
      symlinkSync(join(elsewhere, 'real.json'), join(project, 'Props.drydock.json'), 'file');
    } catch {
      console.warn('this system refused to make a file link, so the link case was not checked');
      ctx.skip();
      return;
    }
    expect(await h.readLibrary(asTab(10), null)).toMatchObject({ ok: false, reason: 'unreadable', detail: TEXT.props.companionLink });
  });

  it("relocateLibrary answers the pick's ref and id, and the tab may then read it", async () => {
    const h = createHandlers(deps);
    addWin(h, 1);
    addTabTo(h, 10, 1);
    writeFileSync(join(project, 'ships', 'A.SoH'), libraryBytes());
    await openIn(h, 10, join(project, 'ships', 'A.SoH'));
    const moved = join(elsewhere, 'Moved.SoH');
    writeLibrary(moved, libraryCompanion('moved-id'));
    expect(await h.readLibrary(asTab(10), '../../elsewhere/Moved.SoH')).toEqual({ ok: false, reason: 'outside' });
    // Cancelled.
    expect(await h.relocateLibrary(asTab(10))).toEqual({ ok: false, reason: 'cancelled' });
    // A plain design picked: notLibrary, and the folder isn't allowed.
    writeFileSync(join(elsewhere, 'Plain.SoH'), libraryBytes());
    picks.push(join(elsewhere, 'Plain.SoH'));
    expect(await h.relocateLibrary(asTab(10))).toEqual({ ok: false, reason: 'notLibrary' });
    expect(await h.readLibrary(asTab(10), '../../elsewhere/Moved.SoH')).toEqual({ ok: false, reason: 'outside' });
    // The library picked: its ref from the design's folder and its id; then the tab may read it, other tabs may not.
    picks.push(moved);
    expect(await h.relocateLibrary(asTab(10))).toEqual({ ok: true, ref: '../../elsewhere/Moved.SoH', id: 'moved-id' });
    expect(await h.readLibrary(asTab(10), '../../elsewhere/Moved.SoH')).toMatchObject({ ok: true, ref: '../../elsewhere/Moved.SoH' });
    addTabTo(h, 11, 1);
    expect(await h.readLibrary(asTab(11), '../elsewhere/Moved.SoH')).toEqual({ ok: false, reason: 'outside' });
    // Only the picked folder itself, not the folders below it.
    mkdirSync(join(elsewhere, 'sub'));
    writeLibrary(join(elsewhere, 'sub', 'Deep.SoH'), libraryCompanion('deep-id'));
    expect(await h.readLibrary(asTab(10), '../../elsewhere/sub/Deep.SoH')).toEqual({ ok: false, reason: 'outside' });
  });

  it('clipFromPage keeps a well-formed props and drops a bad one (keys not strings, dirty not a boolean, companion past the size limit with the bytes)', () => {
    const bytes = new Uint8Array(8);
    const good = { keys: ['prop-1', 'prop-3'], companion: '{}', dirty: false };
    expect(clipFromPage({ bytes, parts: 1, from: 'Props', props: good })).toEqual({ bytes, parts: 1, from: 'Props', props: good });
    // The page never sets the ref: main does at paste.
    expect(clipFromPage({ bytes, parts: 1, from: 'Props', props: { ...good, ref: '../x.SoH' } })?.props).toEqual(good);
    for (const props of [null, 'x', { ...good, keys: [1] }, { ...good, keys: 'prop-1' }, { ...good, dirty: 'no' }, { ...good, companion: 3 }]) {
      const c = clipFromPage({ bytes, parts: 1, from: 'Props', props });
      expect(c, JSON.stringify(props)).toEqual({ bytes, parts: 1, from: 'Props' });
    }
    // The companion counts with the bytes: past the limit together, the props go and the parts stay.
    const big = new Uint8Array(MAX_CLIP_BYTES - 4);
    expect(clipFromPage({ bytes: big, parts: 1, from: 'Props', props: { ...good, companion: '{"a":1}' } })?.props).toBeUndefined();
    expect(clipFromPage({ bytes: big, parts: 1, from: 'Props', props: { ...good, companion: '{}' } })?.props).toEqual({ ...good, companion: '{}' });
    // The clipboard keeps the source path it was given with a clip, and only with one.
    const board = new AppClipboard();
    const clip: ClipData = { bytes, parts: 1, from: 'Props', props: good };
    board.set(clip, '/p/Props.SoH');
    expect(board.source()).toBe('/p/Props.SoH');
    board.set({ bytes, parts: 1, from: 'A' }, null);
    expect(board.source()).toBeNull();
  });
});

describe('a Save As rename reaches the page', () => {
  it('a Save As rename reaches the page: DocumentHost.renameLibraryPaths renames in every undo state', async () => {
    const b = new FakeBridge();
    b.files.set('a.SoH', sampleBytes());
    await b.write('a.SoH', sampleBytes(), true, { text: refCompanion('Props.SoH'), overExisting: '{}', unreadable: false });
    const s = await DocumentSession.start(b, loopDoc());
    await s.openPath('a.SoH');
    const path = (): string | undefined => api.placedPropsOf(s.host.companion).libraries['lib-1']?.path;
    expect(path()).toBe('Props.SoH');
    // Two steps, one undone: the rename reaches the state shown and both others.
    await s.host.edit('Move', [api.transformParts([1], api.translation([1, 0, 0]))]);
    await s.host.edit('Move', [api.transformParts([1], api.translation([1, 0, 0]))]);
    await s.host.undo();
    const label = s.host.undoLabel;
    b.saveAsResult = { ok: true, path: 'ships/a.SoH', notes: [], libraryPaths: { 'Props.SoH': '../Props.SoH' } };
    expect(await s.saveAs()).toBe(true);
    expect(path()).toBe('../Props.SoH');
    // No undo step of its own, and the design stays saved.
    expect(s.host.undoLabel).toBe(label);
    expect(s.dirty).toBe(false);
    await s.host.undo();
    expect(path()).toBe('../Props.SoH');
    await s.host.redo();
    await s.host.redo();
    expect(path()).toBe('../Props.SoH');
    // A ref only in a redo state: the save lists it for main, and a redo after the Save As brings it back rebased.
    const libDoc = new api.DesignDocument(api.applyEdit(api.newDesign('spacecraft', 'Props'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) })).design as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-two', next: 1, props: {} } } as never });
    libDoc.apply(api.commandOfCompanionEdit(api.makeProp('Seat', [1])));
    await s.host.edit('Place Seat', [api.placeProps({ design: libDoc.design, companion: libDoc.companion, path: 'Other.SoH' }, [{ prop: 'prop-1', matrix: api.translation([5, 0, 0]), roomGroup: null }])]);
    expect(api.placedPropsOf(s.host.companion).libraries['lib-2']?.path).toBe('Other.SoH');
    await s.host.undo();
    expect(api.placedPropsOf(s.host.companion).libraries['lib-2']).toBeUndefined();
    b.saveAsResult = { ok: true, path: 'deep/ships/a.SoH', notes: [], libraryPaths: { '../Props.SoH': '../../Props.SoH', 'Other.SoH': '../../Other.SoH' } };
    expect(await s.saveAs()).toBe(true);
    expect([...(b.lastWriteCompanion?.libraryRefs ?? [])].sort()).toEqual(['../Props.SoH', 'Other.SoH']);
    await s.host.redo();
    expect(api.placedPropsOf(s.host.companion).libraries['lib-2']?.path).toBe('../../Other.SoH');
    expect(path()).toBe('../../Props.SoH');
    // Claude's save_design to a path runs saveTo, the same write: its rebased refs reach the history too.
    b.nextWrite = { ok: true, path: 'deep/a.SoH', notes: [], libraryPaths: { '../../Props.SoH': '../Props.SoH' } };
    expect(await s.saveTo('deep/a.SoH')).toBe(true);
    expect(path()).toBe('../Props.SoH');
    expect(s.dirty).toBe(false);
    // The host's own call, straight: nothing to rename is no change.
    expect(await s.host.renameLibraryPaths({ 'Other.SoH': 'x/Other.SoH' })).toBeNull();
  });
});
