// SPDX-License-Identifier: MIT
import { GRID_LIMITS_FT } from '../src/shared/grid-snap';
import * as nodeFs from 'node:fs';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { DEFAULT_LAYOUT } from '../src/shared/layout';
import { checkSettingsPatch, DEFAULT_SETTINGS, SettingsStore } from '../src/main/settings';
import { clashText, editorRows } from '../src/prefs/keymap-editor';
import { actionFor, effectiveKeymap, KEYMAP } from '../src/shared/keys';
import { DEFAULT_DISPLAY } from '../src/shared/display-state';
import { FLOOR_CUT_ABOVE_FT, DEFAULT_EYE_FT } from '@drydock-soh/core/api';

describe('settings', () => {
  let dir: string;
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), 'drydock-settings-'));
  });
  afterEach(() => rmSync(dir, { recursive: true, force: true }));

  it('a missing settings file gives the defaults', () => {
    expect(new SettingsStore(dir).read()).toEqual(DEFAULT_SETTINGS);
  });

  it('a broken settings file gives the defaults and the next save mends it', () => {
    writeFileSync(join(dir, 'settings.json'), '{units:');
    const s = new SettingsStore(dir);
    expect(s.read()).toEqual(DEFAULT_SETTINGS);
    expect(s.update({ units: 'ft' }).units).toBe('ft');
    const onDisk = JSON.parse(readFileSync(join(dir, 'settings.json'), 'utf8'));
    expect(onDisk.units).toBe('ft');
    expect(new SettingsStore(dir).read()).toEqual({ ...DEFAULT_SETTINGS, units: 'ft' });
  });

  it('a wrong-typed field falls back alone', () => {
    writeFileSync(join(dir, 'settings.json'), JSON.stringify({ units: 'yards', recentProjects: ['/p'] }));
    expect(new SettingsStore(dir).read()).toEqual({ ...DEFAULT_SETTINGS, units: 'm', recentProjects: ['/p'] });
    writeFileSync(join(dir, 'settings.json'), JSON.stringify({ units: 'ft', recentProjects: ['/p', 3], lastProject: 7 }));
    expect(new SettingsStore(dir).read()).toEqual({ ...DEFAULT_SETTINGS, units: 'ft' });
    writeFileSync(join(dir, 'settings.json'), '[1, 2]');
    expect(new SettingsStore(dir).read()).toEqual(DEFAULT_SETTINGS);
  });

  it('the settings keep the hook folder, and a wrong-typed one reads as none', () => {
    expect(DEFAULT_SETTINGS.libraryHookDir).toBeNull();
    const s = new SettingsStore(dir);
    expect(s.update({ libraryHookDir: 'C:\\Hook' }).libraryHookDir).toBe('C:\\Hook');
    expect(new SettingsStore(dir).read().libraryHookDir).toBe('C:\\Hook');
    for (const bad of ['', 7, 'relative\\hook', '\\\\nas\\hook', '/tmp/hook', null]) {
      writeFileSync(join(dir, 'settings.json'), JSON.stringify({ libraryHookDir: bad }));
      expect(new SettingsStore(dir).read().libraryHookDir, String(bad)).toBeNull();
    }
    // The page can't set it: main picks it through its folder dialog.
    expect(() => checkSettingsPatch({ libraryHookDir: 'C:/x' })).toThrow();
  });

  it('a settings file with a wrong-typed claudeEndpoint reads as off', () => {
    const file = join(dir, 'settings.json');
    writeFileSync(file, JSON.stringify({ claudeEndpoint: 'yes' }));
    expect(new SettingsStore(dir).read().claudeEndpoint).toBe(false);
    // Off by default, and on only for a true that was saved.
    expect(DEFAULT_SETTINGS.claudeEndpoint).toBe(false);
    writeFileSync(file, JSON.stringify({ claudeEndpoint: true }));
    expect(new SettingsStore(dir).read().claudeEndpoint).toBe(true);
  });

  it('recent projects keep ten, newest first, once each', () => {
    const s = new SettingsStore(dir);
    const open = (p: string) => s.update({ recentProjects: [p, ...s.read().recentProjects], lastProject: p });
    for (let i = 0; i < 12; i++) open(join(dir, `p${i}`));
    open(join(dir, 'p5'));
    const want = [5, 11, 10, 9, 8, 7, 6, 4, 3, 2].map((i) => join(dir, `p${i}`));
    expect(s.read().recentProjects).toEqual(want);
    expect(new SettingsStore(dir).read().recentProjects).toEqual(want);
    expect(s.read().lastProject).toBe(join(dir, 'p5'));
    // More than ten, or one twice, written by hand: reading keeps the first ten, once each.
    writeFileSync(join(dir, 'settings.json'), JSON.stringify({ recentProjects: ['/a', '/a', ...want, '/z'] }));
    expect(new SettingsStore(dir).read().recentProjects).toEqual(['/a', ...want.slice(0, 9)]);
  });

  it('settings: recentFiles keeps absolute strings only; a relative path, "", a number and a missing key read as dropped or []', () => {
    const file = join(dir, 'settings.json');
    writeFileSync(file, JSON.stringify({ units: 'm' }));
    expect(new SettingsStore(dir).read().recentFiles).toEqual([]);
    expect(DEFAULT_SETTINGS.recentFiles).toEqual([]);
    const a = join(dir, 'A.SoH');
    const b = join(dir, 'B.SoH');
    writeFileSync(file, JSON.stringify({ recentFiles: [a, 'rel/B.SoH', '', 3, null, b, a, '.\\C.SoH'] }));
    expect(new SettingsStore(dir).read().recentFiles).toEqual([a, b]);
    // Not a list: none. Past the count: trimmed to it.
    writeFileSync(file, JSON.stringify({ recentFiles: a }));
    expect(new SettingsStore(dir).read().recentFiles).toEqual([]);
    writeFileSync(file, JSON.stringify({ recentCount: 2, recentFiles: [a, b, join(dir, 'C.SoH')] }));
    expect(new SettingsStore(dir).read().recentFiles).toEqual([a, b]);
    // The page can't set it: only main writes the list.
    expect(() => checkSettingsPatch({ recentFiles: [a] })).toThrow();
    new SettingsStore(dir).update({ recentFiles: [b] });
    expect(new SettingsStore(dir).read().recentFiles).toEqual([b]);
  });

  it('a settings file saved with a BOM keeps its recent projects', () => {
    const saved = { ...DEFAULT_SETTINGS, units: 'ft', recentProjects: ['/a', '/b'], lastProject: '/a' };
    writeFileSync(join(dir, 'settings.json'), `\uFEFF${JSON.stringify(saved)}`);
    const s = new SettingsStore(dir);
    expect(s.read()).toEqual(saved);
    s.update({ units: 'm' });
    expect(new SettingsStore(dir).read()).toEqual({ ...saved, units: 'm' });
    expect(s.badCopy).toBeNull();
  });

  it('a file that cannot be parsed is copied to settings.json.bad before the save, and the store says so', () => {
    writeFileSync(join(dir, 'settings.json'), 'not json at all');
    const s = new SettingsStore(dir);
    expect(s.badCopy).toBeNull();
    s.update({ units: 'ft' });
    expect(readFileSync(join(dir, 'settings.json.bad'), 'utf8')).toBe('not json at all');
    expect(s.badCopy).toBe(join(dir, 'settings.json.bad'));
    expect(new SettingsStore(dir).read().units).toBe('ft');
  });

  it('a read that fails for a reason other than a missing file: update throws and the file is left alone', () => {
    const good = JSON.stringify({ units: 'ft', recentProjects: ['/a'], lastProject: '/a' });
    writeFileSync(join(dir, 'settings.json'), good);
    const busy = Object.assign(new Error('EBUSY: resource busy or locked'), { code: 'EBUSY' });
    const fs = {
      ...nodeFs,
      readFileSync: () => {
        throw busy;
      },
    } as typeof nodeFs;
    const s = new SettingsStore(dir, fs);
    expect(s.read()).toEqual(DEFAULT_SETTINGS);
    expect(() => s.update({ units: 'm' })).toThrow(/settings/i);
    expect(readFileSync(join(dir, 'settings.json'), 'utf8')).toBe(good);
    expect(existsSync(join(dir, 'settings.json.bad'))).toBe(false);
  });

  it('a save that fails at the last step leaves the old file and no temporary file', () => {
    const good = JSON.stringify({ units: 'ft', recentProjects: ['/a'], lastProject: '/a' });
    writeFileSync(join(dir, 'settings.json'), good);
    const locked = Object.assign(new Error('EPERM: operation not permitted, rename'), { code: 'EPERM' });
    const fs = {
      ...nodeFs,
      renameSync: () => {
        throw locked;
      },
    } as typeof nodeFs;
    expect(() => new SettingsStore(dir, fs).update({ units: 'm' })).toThrow(locked);
    expect(readFileSync(join(dir, 'settings.json'), 'utf8')).toBe(good);
    expect(readdirSync(dir)).toEqual(['settings.json']);
  });

  it('an update keeps the fields it does not name', () => {
    const s = new SettingsStore(dir);
    s.update({ units: 'ft' });
    s.update({ claudeEndpoint: true });
    s.update({ lastProject: '/p' });
    expect(s.read()).toEqual({ ...DEFAULT_SETTINGS, units: 'ft', lastProject: '/p', claudeEndpoint: true });
  });

  // ------------------------------------------------------------ plan E1 Task 4: the keymap and the new preferences

  const write = (o: unknown): void => writeFileSync(join(dir, 'settings.json'), typeof o === 'string' ? o : JSON.stringify(o));

  it('a 1b-2b settings file reads with the new fields at their defaults, and the old ones unchanged', () => {
    write({ units: 'ft', recentProjects: ['/a'], lastProject: '/a', claudeEndpoint: true });
    expect(new SettingsStore(dir).read()).toEqual({
      units: 'ft', recentProjects: ['/a'], recentFiles: [], lastProject: '/a', claudeEndpoint: true,
      keymap: [], emulate3Button: false, grid: { sizeFt: null, snapFt: null }, defaultProject: null, recentCount: 10, view: DEFAULT_DISPLAY,
      zoomToMouse: true, iconParts: 'drydock', eyeHeightFt: DEFAULT_EYE_FT, eyeHeightFrom: null, effectsPlay: false, libraryHookDir: null,
      gameParts: false, newRoomWalls: 'plain', newRoomPictures: 'plain', hallwayEnds: 'open', newShapeLook: 'plain', newRoomLight: 'Bright', previewBody: 'default', previewCharacter: null, previewKeys: 'classic', previewViews: [0, 0, 10, 20, 300], previewHudStrength: 5, layout: DEFAULT_LAYOUT, playStart: { setting: 'space', stands: 'aboard' }, previewPlanets: 'auto', previewClouds: 'old', resizeWalked: 'leave', floorCutFt: FLOOR_CUT_ABOVE_FT,
      guidePanel: false, claudePaneHeight: 260, readerZoom: 100, claudePaneTold: false, checkForUpdates: true, updateAskedAt: null, aiProvider: null,
    });
    // The controller's ruling: Emulate 3 Button Mouse starts off.
    expect(DEFAULT_SETTINGS.emulate3Button).toBe(false);
  });

  it("Preview's clouds: old for who never chose, kept as chosen, and nothing else is taken", () => {
    write({ units: 'ft', previewPlanets: 'full' });
    const s = new SettingsStore(dir);
    expect(s.read().previewClouds).toBe('old');
    s.update(checkSettingsPatch({ previewClouds: 'new' }));
    expect(new SettingsStore(dir).read()).toMatchObject({ previewPlanets: 'full', previewClouds: 'new' });
    expect(() => checkSettingsPatch({ previewClouds: 'flat' })).toThrow('old or new');
  });

  it('a settings file holding a file.newWindow override loads; the override is not in the effective keymap or the keymap editor rows', () => {
    // File › New Window was removed; a keymap saved before still names it, here on a key File › New could take.
    write({ units: 'ft', keymap: [{ action: 'file.newWindow', context: 'window', chords: [{ code: 'F7' }] }, { action: 'file.save', context: 'window', chords: [{ code: 'F8' }] }] });
    const s = new SettingsStore(dir).read();
    expect(s.units).toBe('ft');
    const km = effectiveKeymap(s.keymap);
    expect(km.some((b) => (b.action as string) === 'file.newWindow')).toBe(false);
    expect(km.length).toBe(KEYMAP.length);
    expect(actionFor({ code: 'F7', ctrl: false, shift: false, alt: false }, ['object', 'window'], km)).toBeNull();
    expect(km.find((b) => b.action === 'file.save')!.chords).toEqual([{ code: 'F8' }]);
    const rows = editorRows(KEYMAP, s.keymap, '').flatMap((g) => g.rows);
    expect(rows.some((r) => (r.action as string) === 'file.newWindow')).toBe(false);
    // F7 is free: binding it to another action shows no clash.
    expect(clashText(km, 'file.open', 'window', { code: 'F7' })).toBeNull();
  });

  it('a rebinding of a UV editor key survives a restart', () => {
    // The UV editor's keys live in the 'uv' context; a saved rebinding of one was dropped when settings were read.
    write({ keymap: [{ action: 'uv.pin', context: 'uv', chords: [{ code: 'KeyK' }] }] });
    const s = new SettingsStore(dir).read();
    expect(s.keymap).toEqual([{ action: 'uv.pin', context: 'uv', chords: [{ code: 'KeyK' }] }]);
    expect(effectiveKeymap(s.keymap).find((b) => b.action === 'uv.pin')!.chords).toEqual([{ code: 'KeyK' }]);
  });

  it('bad keymap entries drop one by one; unknown actions stay in the file', () => {
    write({
      keymap: [
        { action: 'file.save', context: 'window', chords: [{ code: 5 }] },
        { action: 'later.x', context: 'window', chords: [{ code: 'KeyQ' }] },
        { action: 'file.open', context: 'window', chords: [{ code: 'F4' }] },
        { action: 'file.new', context: 'nowhere', chords: [{ code: 'F6' }] },
        { action: 7, context: 'window', chords: [] },
        { action: 'file.saveAs', context: 'window', chords: [{ code: 'KeyS', ctrl: 'yes' }] },
        { action: 'select.click', context: 'window', chords: [{ code: 'Mouse0', gesture: 'tap' }] },
        { action: 'file.close', context: 'window', chords: 'F4' },
        null,
      ],
    });
    const s = new SettingsStore(dir);
    expect(s.read().keymap).toEqual([
      { action: 'later.x', context: 'window', chords: [{ code: 'KeyQ' }] },
      { action: 'file.open', context: 'window', chords: [{ code: 'F4' }] },
    ]);
    s.update({ units: 'm' });
    const onDisk = JSON.parse(readFileSync(join(dir, 'settings.json'), 'utf8'));
    expect(onDisk.keymap.map((o: { action: string }) => o.action)).toEqual(['later.x', 'file.open']);
    expect(onDisk.units).toBe('m');
    // A keymap that isn't a list reads as no changes; the rest of the file is kept.
    write({ units: 'ft', keymap: { 'file.save': 'F2' } });
    expect(new SettingsStore(dir).read()).toEqual({ ...DEFAULT_SETTINGS, units: 'ft' });
  });

  it('an override of the wrong kind is dropped on read', () => {
    write({
      keymap: [
        { action: 'nav.orbit', context: 'window', chords: [{ code: 'KeyO' }] },
        { action: 'view.frameAll', context: 'window', chords: [{ code: 'Mouse3', gesture: 'click' }] },
        // A wheel direction is a key row's only on the zoom rows.
        { action: 'file.save', context: 'window', chords: [{ code: 'WheelUp' }] },
      ],
    });
    expect(new SettingsStore(dir).read().keymap).toEqual([]);
    // The right kind is kept: a side button for orbit, a key or the other wheel direction for zoom.
    const ok = [
      { action: 'nav.orbit', context: 'window', chords: [{ code: 'Mouse3', gesture: 'drag' }] },
      { action: 'nav.zoomIn', context: 'window', chords: [{ code: 'WheelDown' }, { code: 'Equal', ctrl: true }] },
      { action: 'view.frameAll', context: 'window', chords: [] },
    ];
    write({ keymap: ok });
    expect(new SettingsStore(dir).read().keymap).toEqual(ok);
  });

  it('a grid of 0 or a negative snap reads as null; the rest of the file is kept', () => {
    write({ units: 'ft', grid: { sizeFt: 0, snapFt: -1 } });
    expect(new SettingsStore(dir).read()).toEqual({ ...DEFAULT_SETTINGS, units: 'ft' });
    write({ grid: { sizeFt: 2.5, snapFt: 'big' } });
    expect(new SettingsStore(dir).read().grid).toEqual({ sizeFt: 2.5, snapFt: null });
    write({ grid: { sizeFt: Number.MAX_VALUE * 10 } }); // JSON writes Infinity as null
    expect(new SettingsStore(dir).read().grid).toEqual({ sizeFt: null, snapFt: null });
    write('{ "grid": { "sizeFt": 1e999, "snapFt": 0.25 } }'); // parses as Infinity
    expect(new SettingsStore(dir).read().grid).toEqual({ sizeFt: null, snapFt: 0.25 });
  });

  it('a grid or snap outside the limits reads as null, each on its own', () => {
    write({ grid: { sizeFt: 0.1, snapFt: 0.001 } }); // 0.1 ft is under 0.1 m; 0.001 ft is under 1 mm
    expect(new SettingsStore(dir).read().grid).toEqual({ sizeFt: null, snapFt: null });
    write({ grid: { sizeFt: 1000, snapFt: 0.25 } });
    expect(new SettingsStore(dir).read().grid).toEqual({ sizeFt: null, snapFt: 0.25 });
    write({ grid: { sizeFt: GRID_LIMITS_FT.grid[0], snapFt: GRID_LIMITS_FT.snap[1] } });
    expect(new SettingsStore(dir).read().grid).toEqual({ sizeFt: GRID_LIMITS_FT.grid[0], snapFt: GRID_LIMITS_FT.snap[1] });
  });

  it('recentCount trims the recent list', () => {
    write({ recentCount: 3, recentProjects: ['/e', '/d', '/c', '/b', '/a'] });
    const s = new SettingsStore(dir);
    expect(s.read().recentProjects).toEqual(['/e', '/d', '/c']);
    s.update({ recentProjects: ['/f', ...s.read().recentProjects] });
    expect(s.read().recentProjects).toEqual(['/f', '/e', '/d']);
    // Out of 1 to 20, or not whole: 10.
    for (const bad of [0, 21, 2.5, '3', null]) {
      write({ recentCount: bad });
      expect(new SettingsStore(dir).read().recentCount).toBe(10);
    }
    write({ recentCount: 20 });
    expect(new SettingsStore(dir).read().recentCount).toBe(20);
  });

  it('defaultProject is a path or null', () => {
    write({ defaultProject: '/p' });
    expect(new SettingsStore(dir).read().defaultProject).toBe('/p');
    for (const bad of ['', 3, true]) {
      write({ defaultProject: bad });
      expect(new SettingsStore(dir).read().defaultProject).toBeNull();
    }
  });

  it('an unparsable file keeps its .bad copy and loads the defaults, with the new fields', () => {
    write('{ not json');
    const s = new SettingsStore(dir);
    expect(s.read()).toEqual(DEFAULT_SETTINGS);
    expect(DEFAULT_SETTINGS).toMatchObject({ keymap: [], emulate3Button: false, grid: { sizeFt: null, snapFt: null }, defaultProject: null, recentCount: 10 });
    s.update({ units: 'ft' });
    expect(readFileSync(join(dir, 'settings.json.bad'), 'utf8')).toBe('{ not json');
    expect(new SettingsStore(dir).read()).toEqual({ ...DEFAULT_SETTINGS, units: 'ft' });
  });

  it('checkSettingsPatch refuses a project path and keys it does not know', () => {
    expect(() => checkSettingsPatch({ lastProject: '/x' })).toThrow();
    expect(() => checkSettingsPatch({ recentProjects: [] })).toThrow();
    expect(() => checkSettingsPatch({ claudeEndpoint: true })).toThrow();
    expect(() => checkSettingsPatch({ defaultProject: '/x' })).toThrow();
    expect(checkSettingsPatch({ defaultProject: null })).toEqual({ defaultProject: null });
    expect(checkSettingsPatch({ resizeWalked: 'remake' })).toEqual({ resizeWalked: 'remake' });
    expect(() => checkSettingsPatch({ resizeWalked: 'ask' })).toThrow();
    expect(checkSettingsPatch({ floorCutFt: 8 })).toEqual({ floorCutFt: 8 });
    for (const bad of [0, NaN, '8']) expect(() => checkSettingsPatch({ floorCutFt: bad })).toThrow();
    expect(() => checkSettingsPatch({ recentCount: 50 })).toThrow();
    expect(() => checkSettingsPatch({ recentCount: 2.5 })).toThrow();
    expect(() => checkSettingsPatch(null)).toThrow();
    expect(() => checkSettingsPatch([])).toThrow();
  });

  it('checkSettingsPatch takes each field of the right shape and refuses the wrong one', () => {
    const keymap = [{ action: 'file.save', context: 'window', chords: [{ code: 'F2' }] }];
    expect(checkSettingsPatch({ units: 'ft', keymap, emulate3Button: true, grid: { sizeFt: 2, snapFt: null }, recentCount: 5 })).toEqual({
      units: 'ft', keymap, emulate3Button: true, grid: { sizeFt: 2, snapFt: null }, recentCount: 5,
    });
    expect(checkSettingsPatch({})).toEqual({});
    expect(() => checkSettingsPatch({ units: 'yards' })).toThrow();
    expect(() => checkSettingsPatch({ emulate3Button: 'on' })).toThrow();
    expect(() => checkSettingsPatch({ grid: { sizeFt: 0, snapFt: null } })).toThrow();
    expect(() => checkSettingsPatch({ grid: { sizeFt: 1000, snapFt: null } })).toThrow();
    expect(() => checkSettingsPatch({ grid: { sizeFt: null, snapFt: 0.0001 } })).toThrow();
    expect(() => checkSettingsPatch({ grid: { sizeFt: 1 } })).toThrow();
    expect(() => checkSettingsPatch({ grid: { sizeFt: 1, snapFt: 1, more: 1 } })).toThrow();
    expect(() => checkSettingsPatch({ keymap: [{ action: 'file.save', context: 'window', chords: [{ code: 5 }] }] })).toThrow();
    expect(() => checkSettingsPatch({ keymap: [{ action: 'nav.orbit', context: 'window', chords: [{ code: 'KeyO' }] }] })).toThrow();
    expect(() => checkSettingsPatch({ keymap: 'none' })).toThrow();
  });

  it('Preview has the default human until a character is saved whole; the two bodies of older settings were both that one, and a page can not bring a character in', () => {
    const previewCharacter = { file: 'Me.chr', body: '00'.repeat(32), eyeFt: 5.5, flies: false };
    const read = (o: object) => {
      write(o);
      const s = new SettingsStore(dir).read();
      return [s.previewBody, s.previewCharacter];
    };
    expect(read({ previewBody: 'female' })).toEqual(['default', null]);
    expect(read({ previewBody: 'mine' })).toEqual(['default', null]);
    expect(read({ previewBody: 'mine', previewCharacter })).toEqual(['mine', previewCharacter]);
    expect(read({ previewBody: 'mine', previewCharacter: { ...previewCharacter, body: 'no digits' } })).toEqual(['default', null]);
    expect(checkSettingsPatch({ previewBody: 'mine' })).toEqual({ previewBody: 'mine' });
    expect(() => checkSettingsPatch({ previewBody: 'female' })).toThrow();
    expect(() => checkSettingsPatch({ previewCharacter })).toThrow();
  });

  it("zoomToMouse defaults to true and eyeHeightFt to core's DEFAULT_EYE_FT, 5.512 ft; bad values read as the defaults", () => {
    expect(DEFAULT_SETTINGS.zoomToMouse).toBe(true);
    expect(DEFAULT_SETTINGS.eyeHeightFt).toBe(DEFAULT_EYE_FT);
    expect(DEFAULT_SETTINGS.eyeHeightFt).toBeCloseTo(5.512, 3);
    expect(DEFAULT_SETTINGS.eyeHeightFrom).toBeNull();
    write({ zoomToMouse: false, eyeHeightFt: 6, eyeHeightFrom: 'Ana.chr' });
    expect(new SettingsStore(dir).read()).toMatchObject({ zoomToMouse: false, eyeHeightFt: 6, eyeHeightFrom: 'Ana.chr' });
    for (const bad of [{ zoomToMouse: 'no', eyeHeightFt: 0.5, eyeHeightFrom: 3 }, { zoomToMouse: 0, eyeHeightFt: 21, eyeHeightFrom: '' }, { eyeHeightFt: 'tall' }, { eyeHeightFt: Number.NaN }]) {
      write(bad);
      expect(new SettingsStore(dir).read(), JSON.stringify(bad)).toMatchObject({ zoomToMouse: true, eyeHeightFt: DEFAULT_EYE_FT, eyeHeightFrom: null });
    }
    // The page may change all three, each of the right shape.
    expect(checkSettingsPatch({ zoomToMouse: false, eyeHeightFt: 1, eyeHeightFrom: null })).toEqual({ zoomToMouse: false, eyeHeightFt: 1, eyeHeightFrom: null });
    expect(checkSettingsPatch({ eyeHeightFt: 20, eyeHeightFrom: 'Ana.chr' })).toEqual({ eyeHeightFt: 20, eyeHeightFrom: 'Ana.chr' });
    for (const bad of [{ zoomToMouse: 'yes' }, { eyeHeightFt: 0.9 }, { eyeHeightFt: 20.1 }, { eyeHeightFt: '6' }, { eyeHeightFrom: 7 }, { eyeHeightFrom: '' }]) expect(() => checkSettingsPatch(bad), JSON.stringify(bad)).toThrow();
  });

  it('effectsPlay defaults to false and accepts only booleans', () => {
    expect(DEFAULT_SETTINGS.effectsPlay).toBe(false);
    write({ effectsPlay: true });
    expect(new SettingsStore(dir).read().effectsPlay).toBe(true);
    for (const bad of ['yes', 1, null, {}]) {
      write({ effectsPlay: bad });
      expect(new SettingsStore(dir).read().effectsPlay, JSON.stringify(bad)).toBe(false);
      expect(() => checkSettingsPatch({ effectsPlay: bad }), JSON.stringify(bad)).toThrow();
    }
    expect(checkSettingsPatch({ effectsPlay: true })).toEqual({ effectsPlay: true });
    expect(checkSettingsPatch({ effectsPlay: false })).toEqual({ effectsPlay: false });
    // Kept across a save, as every setting is.
    const store = new SettingsStore(dir);
    store.update({ effectsPlay: true });
    expect(new SettingsStore(dir).read().effectsPlay).toBe(true);
  });

  it('iconParts defaults to drydock and accepts only drydock or game', () => {
    expect(DEFAULT_SETTINGS.iconParts).toBe('drydock');
    write({ iconParts: 'game' });
    expect(new SettingsStore(dir).read().iconParts).toBe('game');
    for (const bad of ['Game', 1, null, true]) {
      write({ iconParts: bad });
      expect(new SettingsStore(dir).read().iconParts, JSON.stringify(bad)).toBe('drydock');
    }
    expect(checkSettingsPatch({ iconParts: 'game' })).toEqual({ iconParts: 'game' });
    expect(checkSettingsPatch({ iconParts: 'drydock' })).toEqual({ iconParts: 'drydock' });
    for (const bad of ['ours', true, null]) expect(() => checkSettingsPatch({ iconParts: bad }), JSON.stringify(bad)).toThrow(/iconParts/);
  });

  it('shared code imports nothing from the renderer, main, preload or prefs, and ipc.ts only types from core', () => {
    const dir = fileURLToPath(new URL('../src/shared/', import.meta.url));
    const bad: string[] = [];
    for (const f of readdirSync(dir).filter((n) => n.endsWith('.ts'))) {
      const text = readFileSync(join(dir, f), 'utf8');
      for (const m of text.matchAll(/\b(?:from|import)\s*\(?\s*['"]\.\.\/(renderer|main|preload|prefs|shell|worker)\b/g)) bad.push(`${f} imports ${m[1]}`);
    }
    expect(bad).toEqual([]);
    // The preloads bundle ipc.ts: a value import from core would carry all of core into them.
    expect(readFileSync(join(dir, 'ipc.ts'), 'utf8')).not.toMatch(/^import (?!type )[^;]*['"]@drydock-soh\/core/m);
  });

  it('Settings.view defaults to DEFAULT_DISPLAY; a bad shading falls back on its own; checkSettingsPatch takes view', () => {
    expect(DEFAULT_SETTINGS.view).toEqual(DEFAULT_DISPLAY);
    write({ units: 'ft', view: { shading: 'cartoon', xray: true, faceOrientation: true } });
    expect(new SettingsStore(dir).read()).toMatchObject({ units: 'ft', view: { shading: 'solid', xray: true, faceOrientation: true } });
    write({ view: 'wireframe' });
    expect(new SettingsStore(dir).read().view).toEqual(DEFAULT_DISPLAY);
    const wire = { shading: 'wireframe', xray: false, faceOrientation: false } as const;
    for (const view of [{ ...wire, shading: 'game' }, { ...wire, shading: 'form' }, wire] as const) {
      expect(checkSettingsPatch({ view })).toEqual({ view });
      expect(new SettingsStore(dir).update(checkSettingsPatch({ view })).view).toEqual(view);
      expect(new SettingsStore(dir).read().view).toEqual(view);
    }
    expect(() => checkSettingsPatch({ view: { shading: 'wireframe' } })).toThrow();
    expect(() => checkSettingsPatch({ view: { ...wire, xray: 'on' } })).toThrow();
  });

  it('the keymap is bounded: one entry a row (the last wins), at most 1,000 entries, 100-character ids and 8 chords', () => {
    const save = (code: string) => ({ action: 'file.save', context: 'window', chords: [{ code }] });
    write({ keymap: [save('F2'), { action: 'file.open', context: 'window', chords: [] }, save('F3')] });
    expect(new SettingsStore(dir).read().keymap).toEqual([{ action: 'file.open', context: 'window', chords: [] }, save('F3')]);
    // The same action in another context is another row.
    write({ keymap: [save('F2'), { ...save('F4'), context: 'edit' }] });
    expect(new SettingsStore(dir).read().keymap).toHaveLength(2);
    const long = { action: `later.${'x'.repeat(100)}`, context: 'window', chords: [] };
    const many = { action: 'file.open', context: 'window', chords: Array.from({ length: 9 }, (_, i) => ({ code: `F${i + 1}` })) };
    write({ keymap: [long, many, save('F2')] });
    expect(new SettingsStore(dir).read().keymap).toEqual([save('F2')]);
    const lots = Array.from({ length: 1001 }, (_, i) => ({ action: `later.a${i}`, context: 'window', chords: [] }));
    write({ keymap: lots });
    expect(new SettingsStore(dir).read().keymap).toHaveLength(1000);
    expect(() => checkSettingsPatch({ keymap: [long] })).toThrow();
    expect(() => checkSettingsPatch({ keymap: [many] })).toThrow();
    expect(() => checkSettingsPatch({ keymap: lots })).toThrow();
    expect(checkSettingsPatch({ keymap: [save('F2'), save('F3')] })).toEqual({ keymap: [save('F3')] });
  });

  it('a page change longer than the bound is refused before it is read entry by entry; a long file is read in one pass', () => {
    const save = (code: string) => ({ action: 'file.save', context: 'window', chords: [{ code }] });
    // 1,001 copies of one entry would be one row after the dedupe: the length is checked first (Task 4 re-review, A)
    expect(() => checkSettingsPatch({ keymap: Array.from({ length: 1001 }, () => save('F2')) })).toThrow(/at most 1000/);
    // 200,000 entries in the file: the last per row kept in its place, in one pass over the list
    const many = Array.from({ length: 200_000 }, (_, i) => ({ action: `later.a${i % 1500}`, context: 'window', chords: [] }));
    write({ keymap: [...many, save('F2')] });
    const read = new SettingsStore(dir).read().keymap;
    expect(read).toHaveLength(1000);
    // a0 to a499 last appear after a500 to a1499, so the first thousand kept are a500 on
    expect(read[0]).toEqual({ action: 'later.a500', context: 'window', chords: [] });
  });
});

