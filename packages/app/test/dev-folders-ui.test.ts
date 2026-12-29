// SPDX-License-Identifier: MIT
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import type { MenuItemConstructorOptions } from 'electron';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { MOD_GUIDE_FRONT, modGuidePages } from '../src/main/guide-pages';
import { menuTemplate } from '../src/main/menu';
import type { DevFolderValidationView, ModsBridge } from '../src/preload/mods-bridge';
import { createDevFoldersPanel } from '../src/renderer/mods/dev-folders-panel';
import { KEYMAP } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';

const appDir = fileURLToPath(new URL('..', import.meta.url));

class FakeElement {
  readonly tagName: string;
  className = '';
  type = '';
  disabled = false;
  style: Record<string, string> = {};
  readonly children: FakeElement[] = [];
  readonly attrs = new Map<string, string>();
  private readonly listeners = new Map<string, Array<(ev: unknown) => void>>();
  private _text = '';

  constructor(tag: string) {
    this.tagName = tag.toUpperCase();
  }

  get firstChild(): FakeElement | null {
    return this.children[0] ?? null;
  }

  get textContent(): string {
    if (this.children.length === 0) return this._text;
    return this._text + this.children.map((c) => c.textContent).join('');
  }

  set textContent(v: string) {
    this._text = v;
    this.children.length = 0;
  }

  append(...nodes: Array<FakeElement | string>): void {
    for (const node of nodes) {
      if (typeof node === 'string') {
        const span = new FakeElement('text');
        span.textContent = node;
        this.children.push(span);
      } else {
        this.children.push(node);
      }
    }
  }

  removeChild(child: FakeElement): FakeElement {
    const idx = this.children.indexOf(child);
    if (idx >= 0) this.children.splice(idx, 1);
    return child;
  }

  setAttribute(name: string, value: string): void {
    this.attrs.set(name, value);
  }

  getAttribute(name: string): string | null {
    return this.attrs.get(name) ?? null;
  }

  addEventListener(type: string, fn: (ev: unknown) => void): void {
    const list = this.listeners.get(type) ?? [];
    list.push(fn);
    this.listeners.set(type, list);
  }

  removeEventListener(type: string, fn: (ev: unknown) => void): void {
    const list = this.listeners.get(type);
    if (!list) return;
    const idx = list.indexOf(fn);
    if (idx >= 0) list.splice(idx, 1);
  }

  click(): void {
    for (const fn of [...(this.listeners.get('click') ?? [])]) {
      fn({ type: 'click', target: this });
    }
  }

  findAll(pred: (el: FakeElement) => boolean): FakeElement[] {
    const out: FakeElement[] = [];
    if (pred(this)) out.push(this);
    for (const child of this.children) out.push(...child.findAll(pred));
    return out;
  }

  findByTestId(id: string): FakeElement | null {
    return this.findAll((el) => el.getAttribute('data-testid') === id)[0] ?? null;
  }
}

async function flushMicrotasks(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
}

const tempDirs: string[] = [];

afterEach(() => {
  vi.unstubAllGlobals();
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop()!;
    rmSync(dir, { recursive: true, force: true });
  }
});

function setupDomAndBridge(bridge: Partial<ModsBridge>): void {
  vi.stubGlobal('document', {
    createElement: (tag: string) => new FakeElement(tag),
  });
  vi.stubGlobal('drydockMods', bridge);
}

describe('Dev Mod Folders panel', () => {
  it('explains unsigned local-only execution and renders empty state', async () => {
    const listDevFolders = vi.fn(async () => []);
    setupDomAndBridge({ listDevFolders });

    const handle = createDevFoldersPanel();
    const root = handle.element as unknown as FakeElement;
    await handle.refresh();

    expect(listDevFolders).toHaveBeenCalledTimes(1);
    expect(root.textContent).toContain('unsigned/local-only');
    expect(root.textContent).toContain('RFC1918');
    expect(root.textContent).toContain('No dev mod folders configured yet');

    handle.dispose();
  });

  it('adds and removes dev folders and calls onReloaded', async () => {
    let folders = ['C:\\dev\\alpha'];
    const onReloaded = vi.fn();
    const validation: DevFolderValidationView = {
      folder: 'C:\\dev\\beta',
      status: 'unsigned',
      id: 'beta',
      name: 'Beta Mod',
      version: '0.2.0',
      errors: [],
    };
    const addDevFolder = vi.fn(async () => {
      folders = [...folders, 'C:\\dev\\beta'];
      return { ok: true, devFolders: folders, validation };
    });
    const removeDevFolder = vi.fn(async (folder: string) => {
      folders = folders.filter((f) => f !== folder);
      return { ok: true, devFolders: folders };
    });
    const listDevFolders = vi.fn(async () => folders);

    setupDomAndBridge({ listDevFolders, addDevFolder, removeDevFolder });
    const handle = createDevFoldersPanel({ onReloaded });
    const root = handle.element as unknown as FakeElement;
    await handle.refresh();

    expect(root.findAll((el) => el.getAttribute('data-folder-row') !== null)).toHaveLength(1);

    // Click Add Dev Folder…
    root.findByTestId('dev-folders-add')!.click();
    await flushMicrotasks();

    expect(addDevFolder).toHaveBeenCalledTimes(1);
    expect(onReloaded).toHaveBeenCalledTimes(1);
    expect(root.findAll((el) => el.getAttribute('data-folder-row') !== null)).toHaveLength(2);
    expect(root.textContent).toContain('Beta Mod (beta)');
    expect(root.textContent).toContain('Unsigned');

    // Click Remove on beta
    const removeBeta = root.findAll((el) => el.getAttribute('data-remove-folder') === 'C:\\dev\\beta')[0]!;
    removeBeta.click();
    await flushMicrotasks();

    expect(removeDevFolder).toHaveBeenCalledWith('C:\\dev\\beta');
    expect(onReloaded).toHaveBeenCalledTimes(2);
    expect(root.findAll((el) => el.getAttribute('data-folder-row') !== null)).toHaveLength(1);
    expect(root.findAll((el) => el.getAttribute('data-dev-folder') === 'C:\\dev\\beta')).toHaveLength(0);

    handle.dispose();
  });

  it('ignores cancelled folder picker without triggering onReloaded', async () => {
    const onReloaded = vi.fn();
    const addDevFolder = vi.fn(async () => ({ ok: false, devFolders: [], reason: 'cancelled' }));
    setupDomAndBridge({ listDevFolders: async () => [], addDevFolder });

    const handle = createDevFoldersPanel({ onReloaded });
    const root = handle.element as unknown as FakeElement;
    await handle.refresh();

    root.findByTestId('dev-folders-add')!.click();
    await flushMicrotasks();

    expect(addDevFolder).toHaveBeenCalledTimes(1);
    expect(onReloaded).not.toHaveBeenCalled();
    expect(root.findByTestId('dev-folders-notice')!.textContent).toBe('');

    handle.dispose();
  });

  it('renders Validate & Reload All status table with OK, Unsigned, and multi-error rows and triggers onReloaded', async () => {
    const onReloaded = vi.fn();
    const results: DevFolderValidationView[] = [
      {
        folder: 'C:\\dev\\signed-mod',
        status: 'ok',
        id: 'signed',
        name: 'Signed HUD',
        version: '1.2.0',
        errors: [],
      },
      {
        folder: 'C:\\dev\\local-mod',
        status: 'unsigned',
        id: 'local',
        name: 'Local FX',
        version: '0.1.0',
        errors: [],
      },
      {
        folder: 'C:\\dev\\broken-mod',
        status: 'error',
        id: 'broken',
        name: 'Broken Pack',
        errors: [
          'mod.json: field "objects[0].icon" must be one of the 12 allowed icon keys',
          'displays.json: widget "bar" is missing required field "metric"',
        ],
      },
    ];
    const validateDevFolders = vi.fn(async () => results);

    setupDomAndBridge({
      listDevFolders: async () => results.map((r) => r.folder),
      validateDevFolders,
    });

    const handle = createDevFoldersPanel({ onReloaded });
    const root = handle.element as unknown as FakeElement;
    await handle.refresh();

    root.findByTestId('dev-folders-reload')!.click();
    await flushMicrotasks();

    expect(validateDevFolders).toHaveBeenCalledTimes(1);
    expect(onReloaded).toHaveBeenCalledTimes(1);

    const table = root.findByTestId('dev-folders-status-table')!;
    expect(table).not.toBeNull();

    const rows = table.findAll((el) => el.tagName === 'TR' && el.getAttribute('data-dev-status') !== null);
    expect(rows).toHaveLength(3);
    expect(rows[0]!.getAttribute('data-dev-status')).toBe('ok');
    expect(rows[0]!.textContent).toContain('OK');
    expect(rows[0]!.textContent).toContain('Signed HUD (signed) v1.2.0');

    expect(rows[1]!.getAttribute('data-dev-status')).toBe('unsigned');
    expect(rows[1]!.textContent).toContain('Unsigned');
    expect(rows[1]!.textContent).toContain('Local FX (local) v0.1.0');

    expect(rows[2]!.getAttribute('data-dev-status')).toBe('error');
    expect(rows[2]!.textContent).toContain('Error');
    const errorItems = rows[2]!.findAll((el) => el.tagName === 'LI');
    expect(errorItems.map((li) => li.textContent)).toEqual([
      'mod.json: field "objects[0].icon" must be one of the 12 allowed icon keys',
      'displays.json: widget "bar" is missing required field "metric"',
    ]);

    expect(root.findByTestId('dev-folders-notice')!.textContent).toContain('1 OK, 1 Unsigned, 1 Error');

    handle.dispose();
  });

  it('contains zero literal hex colors in dev-folders-panel.ts', () => {
    const src = readFileSync(join(appDir, 'src', 'renderer', 'mods', 'dev-folders-panel.ts'), 'utf8');
    expect(src).not.toMatch(/\b0x[0-9a-fA-F]{6}\b|#[0-9a-fA-F]{3}(?:[0-9a-fA-F]{3})?\b/);
  });
});

describe('shell-preload.ts parity', () => {
  it('exposes all 11 new MODS_CHANNELS methods on shell windows', () => {
    const src = readFileSync(join(appDir, 'src', 'preload', 'shell-preload.ts'), 'utf8');
    for (const method of [
      'catalogFeatures',
      'listDevFolders',
      'addDevFolder',
      'removeDevFolder',
      'validateDevFolders',
      'packBuilderOpen',
      'packBuilderSaveFolder',
      'packBuilderExportZip',
      'packBuilderInstallLocal',
      'bundledPacksList',
      'bundledPacksSet',
    ]) {
      expect(src).toContain(`${method}:`);
      expect(src).toContain(`MODS_CHANNELS.${method}`);
    }
  });
});

describe('Offline Mod Authoring Guide', () => {
  it('loads README.md and docs/*.md from a mod-docs directory with reader-compatible paths', () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-mod-docs-'));
    tempDirs.push(dir);
    mkdirSync(join(dir, 'docs'), { recursive: true });
    writeFileSync(join(dir, 'README.md'), '# Mod Docs\n\n- [Start](docs/getting-started.md)\n');
    writeFileSync(join(dir, 'docs', 'getting-started.md'), '# Getting Started\n');
    writeFileSync(join(dir, 'docs', 'asset-packs.md'), '# Asset Packs\n');
    writeFileSync(join(dir, 'docs', 'ignore.txt'), 'not markdown');

    const pages = modGuidePages(dir);
    expect(pages.map((p) => p.path)).toEqual([
      MOD_GUIDE_FRONT,
      'guide/docs/asset-packs.md',
      'guide/docs/getting-started.md',
    ]);
    expect(pages[0]!.text).toContain('# Mod Docs');
  });

  it('returns an empty list when mod-docs directory is missing', () => {
    expect(modGuidePages(join(tmpdir(), 'nonexistent-drydock-mod-docs-xyz'))).toEqual([]);
  });

  it('adds Help › Mod Authoring Guide menu item when openModGuide is provided', () => {
    const openModGuide = vi.fn();
    const getItem = (empty: boolean, questionUp: boolean, withCb: boolean) => {
      const menus = menuTemplate({
        platform: 'win32',
        dev: false,
        command: () => undefined,
        keymap: KEYMAP,
        clip: false,
        empty,
        questionUp,
        ...(withCb ? { openModGuide } : {}),
      });
      const help = menus.find((m) => m.label === TEXT.menu.help)!;
      return (help.submenu as MenuItemConstructorOptions[]).find((i) => i.label === 'Mod Authoring Guide');
    };

    expect(getItem(false, false, false)).toBeUndefined();
    const item = getItem(true, false, true)!;
    expect(item).toBeDefined();
    expect(item.enabled).not.toBe(false);
    (item.click as () => void)();
    expect(openModGuide).toHaveBeenCalledTimes(1);
    expect(getItem(false, true, true)?.enabled).toBe(false);
  });
});
