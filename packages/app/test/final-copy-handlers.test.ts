// SPDX-License-Identifier: MIT
// The tab handlers of the final copy (Systems S1 Task 7; Task 9s item 12, M6): writeFinalCopy's refusals and its one
// good path, and finalCopyOf. FinalCopies itself is covered in final-copy.test.ts; here it is a fake.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { AppClipboard } from '../src/main/app-clipboard';
import { FileGuard, type Watcher } from '../src/main/file-guard';
import { createHandlers, type HandlerDeps, type Handlers } from '../src/main/ipc-handlers';
import { SettingsStore } from '../src/main/settings';
import { asTab, asWin, TabModel } from '../src/main/tabs';
import { WindowRegistry } from '../src/main/windows';
import { TEXT } from '../src/shared/text';
import { CompanionCopies } from '@drydock-soh/tools';

const noWatch: Watcher = () => () => undefined;
const SOURCE = 'a'.repeat(64);

describe('the final copy handlers', () => {
  let base: string;
  let file: string;
  let tabs: TabModel;
  let deps: HandlerDeps;
  let writes: { tab: number; design: string; bytes: Uint8Array; source: string | undefined }[];
  let currentFor: string[];
  /** Whether the copy on disk is still the one Drydock wrote. */
  let drydocks = true;

  beforeEach(() => {
    base = mkdtempSync(join(tmpdir(), 'drydock-final-handlers-'));
    mkdirSync(join(base, 'project'));
    file = join(base, 'project', 'Ship.SoH');
    writeFileSync(file, api.saveDesign(api.newDesign('spacecraft', 'Ship')));
    writes = [];
    currentFor = [];
    tabs = new TabModel();
    const settings = new SettingsStore(join(base, 'settings'));
    settings.update({ lastProject: join(base, 'project') });
    deps = {
      settings,
      registry: new WindowRegistry(),
      tabs,
      platform: process.platform,
      documentsDir: () => base,
      newGuard: () => new FileGuard({ watch: noWatch }),
      clipboard: new AppClipboard(),
      dialogs: { open: async () => null, openFolder: async () => null, saveAs: async () => null, ask: async (_w, q) => q.cancelId },
      windows: { create: () => undefined, openTab: () => asTab(99), focusTab: () => undefined, closeTab: () => undefined, setTitle: () => undefined, send: () => undefined },
      finalCopies: {
        write: async (tab, design, bytes, o) => {
          writes.push({ tab, design, bytes, source: o?.source });
          return { ok: true, path: design.replace(/\.soh$/i, '.final.SoH') };
        },
        current: async (design) => {
          currentFor.push(design);
          return 'a-hash';
        },
        wrote: async (path) => path.endsWith('.final.SoH') && drydocks,
      },
    };
  });
  afterEach(() => rmSync(base, { recursive: true, force: true }));

  /** Tab 10 in window 1, with the design file open when `open`. */
  async function tab10(h: Handlers, open: boolean): Promise<void> {
    tabs.addWindow(asWin(1));
    h.addWindow(asWin(1), { from: null });
    tabs.addTab(asWin(1), asTab(10));
    h.addTab(asTab(10), asWin(1), null);
    if (!open) return;
    deps.registry.claim(asTab(10), file);
    const r = await h.openPath(asTab(10), file);
    if (!r.ok) throw new Error(`couldn't open ${file}`);
    h.opened(asTab(10), r.token, true);
  }
  const state = (dirty: boolean) => ({ path: file, name: 'Ship.SoH', dirty, undoLabel: null, redoLabel: null });
  const bytes = new Uint8Array([1, 2, 3]);

  it('refuses a bad argument by throwing, and writes nothing', async () => {
    const h = createHandlers(deps);
    await tab10(h, true);
    h.setDocumentState(asTab(10), state(false));
    await expect(h.writeFinalCopy(asTab(10), 'not bytes', SOURCE)).rejects.toThrow(/writeFinalCopy/);
    await expect(h.writeFinalCopy(asTab(10), bytes, 'nothex')).rejects.toThrow(/writeFinalCopy/);
    await expect(h.writeFinalCopy(asTab(10), bytes, 5)).rejects.toThrow(/writeFinalCopy/);
    expect(writes).toEqual([]);
  });

  it('says the library runs on Windows only when the app has no final copies', async () => {
    delete deps.finalCopies;
    const h = createHandlers(deps);
    await tab10(h, true);
    h.setDocumentState(asTab(10), state(false));
    expect(await h.writeFinalCopy(asTab(10), bytes, SOURCE)).toEqual({ ok: false, text: TEXT.library.linux });
  });

  it('a design with no file gets TEXT.finalize.noFile', async () => {
    const h = createHandlers(deps);
    await tab10(h, false);
    h.setDocumentState(asTab(10), { path: null, name: 'Untitled', dirty: false, undoLabel: null, redoLabel: null });
    expect(await h.writeFinalCopy(asTab(10), bytes, SOURCE)).toEqual({ ok: false, text: TEXT.finalize.noFile });
    expect(writes).toEqual([]);
  });

  it('unsaved changes, or no document state yet, get TEXT.finalize.unsaved', async () => {
    const h = createHandlers(deps);
    await tab10(h, true);
    expect(await h.writeFinalCopy(asTab(10), bytes, SOURCE)).toEqual({ ok: false, text: TEXT.finalize.unsaved }); // no state reported
    h.setDocumentState(asTab(10), state(true));
    expect(await h.writeFinalCopy(asTab(10), bytes, SOURCE)).toEqual({ ok: false, text: TEXT.finalize.unsaved });
    expect(writes).toEqual([]);
  });

  it("a saved design's copy is written beside its file, with the plan's source hash", async () => {
    const h = createHandlers(deps);
    await tab10(h, true);
    h.setDocumentState(asTab(10), state(false));
    const r = await h.writeFinalCopy(asTab(10), bytes, SOURCE);
    expect(r).toMatchObject({ ok: true });
    expect(writes).toHaveLength(1);
    expect(writes[0]).toMatchObject({ tab: 10, source: SOURCE });
    expect(writes[0]!.design.toLowerCase()).toBe(file.toLowerCase());
    expect([...writes[0]!.bytes]).toEqual([1, 2, 3]);
  });

  it('the final copy opens with the notes kept for it and no question, and asks once the game has saved over it', async () => {
    deps.copies = new CompanionCopies(join(base, 'kept'));
    const h = createHandlers(deps);
    await tab10(h, true);
    h.setDocumentState(asTab(10), state(false));
    const notes = '{ "drydock": 1, "ignored": [{ "check": "rooms-overlap", "weight": "shows" }] }';
    const r = await h.writeFinalCopy(asTab(10), bytes, SOURCE, notes);
    if (!r.ok) throw new Error(r.text);
    writeFileSync(r.path, api.saveDesign(api.newDesign('spacecraft', 'Ship')));
    const open = async () => {
      deps.registry.claim(asTab(10), r.path);
      const o = await h.openPath(asTab(10), r.path);
      if (!o.ok) throw new Error("couldn't open the copy");
      return o;
    };
    drydocks = true;
    const own = await open();
    expect([own.companionText, own.lostNotes]).toEqual([notes, undefined]);
    drydocks = false;
    const theirs = await open();
    expect([theirs.companionText, theirs.lostNotes?.text]).toEqual([null, notes]);
  });

  it("finalCopyOf asks for the tab's file's copy; null with no file or no final copies", async () => {
    const h = createHandlers(deps);
    await tab10(h, true);
    expect(await h.finalCopyOf(asTab(10))).toBe('a-hash');
    expect(currentFor.map((p) => p.toLowerCase())).toEqual([file.toLowerCase()]);
    // No final copies (off Windows): a fresh app with the tab registered, so nothing but the missing copies gives null.
    delete deps.finalCopies;
    tabs = new TabModel();
    deps = { ...deps, tabs, registry: new WindowRegistry() };
    const h2 = createHandlers(deps);
    await tab10(h2, true);
    expect(await h2.finalCopyOf(asTab(10))).toBeNull();
  });

  it('finalCopyOf is null for a design with no file, and asks nothing', async () => {
    const h = createHandlers(deps);
    await tab10(h, false);
    h.setDocumentState(asTab(10), { path: null, name: 'Untitled', dirty: false, undoLabel: null, redoLabel: null });
    expect(await h.finalCopyOf(asTab(10))).toBeNull();
    expect(currentFor).toEqual([]);
  });
});
