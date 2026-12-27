// SPDX-License-Identifier: MIT
// Saving, reopening and recovering paint layers in the app (Surface C Task 5), from the page's session through its
// worker to main's handlers and real files: nothing painted is lost on any path, and what isn't saved is said.
import { NOTES_UNREAD } from '../src/shared/notes-unread';
import { createHash } from 'node:crypto';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { layersToWrite } from '../src/main/layer-files';
import { textureSourcesHandler } from '../src/main/texture-files';
import { TEXT } from '../src/shared/text';
import { settle } from './helpers/loop-host';
import { entryOf, layersOf, paint, paintedOf, picture, pixelsOf, plated, rgba, sheetOf, startLayers } from './helpers/paint';
import { realMain, type RealMain, type Tab } from './helpers/real-main';
import { asOlder, putInside, textInside } from './helpers/inside';
import { CompanionCopies, splitSoh, type Session } from '@drydock-soh/tools';

// Every rename and link main makes is heard here, so a test can look at the disk as it is between two writes, or refuse one.
const disk = vi.hoisted(() => ({ after: null as (() => void) | null, refuse: null as ((op: string, to: string) => string | null) | null, look: null as ((op: string, path: string) => void) | null }));
vi.mock('node:fs/promises', async (orig) => {
  const real = await orig<typeof import('node:fs/promises')>();
  const heard = (op: 'rename' | 'link' | 'open' | 'writeFile') => async (...a: unknown[]): Promise<unknown> => {
    const code = disk.refuse?.(op, String(op === 'open' || op === 'writeFile' ? a[0] : a[1])) ?? null;
    if (code !== null) throw Object.assign(new Error(`${code}: refused`), { code });
    const r = await (real[op] as (...x: unknown[]) => Promise<unknown>)(...a);
    if (op === 'rename' || op === 'link') disk.after?.();
    return r;
  };
  // What reads a file or looks at it: a test may refuse it there, or let time pass.
  const seen = (op: 'lstat' | 'readFile') => async (...a: unknown[]): Promise<unknown> => {
    disk.look?.(op, String(a[0]));
    return (real[op] as (...x: unknown[]) => Promise<unknown>)(...a);
  };
  return { ...real, default: real, lstat: seen('lstat'), readFile: seen('readFile'), rename: heard('rename'), link: heard('link'), open: heard('open'), writeFile: heard('writeFile') };
});

const sha = (b: Uint8Array): string => createHash('sha256').update(b).digest('hex');
let base: string;
let dir: string;
let main: RealMain;
let t: Tab;
const at = (f: string): string => join(dir, f);
const ship = (): string => at('Ship.SoH');
const read = (f: string): Uint8Array => new Uint8Array(readFileSync(at(f)));
const textures = (d = dir): string[] => readdirSync(join(d, 'textures')).filter((f) => !f.startsWith('.')).sort();
const [A, B] = ['textures/Plate-layer-1.png', 'textures/Plate-layer-2.png'];

/** A Drydock started anew on folder `d`, with a design opened in it. */
const restart = async (file: string, d = dir, answers: number[] = []): Promise<Tab> => {
  const m = realMain(d, join(base, `settings-${d === dir ? 'own' : 'copy'}`));
  const x = await m.tab(file, answers);
  await settle();
  return x;
};

beforeEach(async () => {
  base = mkdtempSync(join(tmpdir(), 'drydock-paint-save-'));
  dir = join(base, 'project');
  main = realMain(dir, join(base, 'settings-own'));
  const p = plated();
  mkdirSync(at('textures'));
  writeFileSync(ship(), p.bytes);
  writeFileSync(at('Ship.drydock.json'), p.text);
  writeFileSync(at('textures/plate.png'), p.source);
  t = await main.tab(ship());
  expect(t.said).toEqual([]);
  await startLayers(t.s.host);
  expect(await t.s.save()).toBe(true);
  t.said.length = 0;
});
afterEach(() => {
  disk.after = null;
  disk.refuse = null;
  disk.look = null;
  vi.restoreAllMocks();
  rmSync(base, { recursive: true, force: true });
});

describe('saving paint', () => {
  it('saving commits without a step, and Ctrl+Z then takes back the stroke', async () => {
    const before = sheetOf(t.s.host);
    await paint(t.s.host, picture(2));
    expect(t.s.dirty).toBe(true);
    expect(await t.s.save()).toBe(true);
    expect(t.s.dirty).toBe(false);
    expect(t.s.host.undoLabel).toBe('Paint');
    expect(sheetOf(t.s.host)).not.toEqual(before);
    const r = await restart(ship());
    expect(r.said).toEqual([]);
    expect(r.s.dirty).toBe(false);
    expect(pixelsOf(r.s.host)).toEqual(pixelsOf(t.s.host));
    expect(sheetOf(r.s.host)).toEqual(sheetOf(t.s.host));
    expect(textures()).toEqual(['Plate-layer-1.png', 'Plate-layer-2.png', 'plate.png']);
    await t.s.host.undo();
    expect(sheetOf(t.s.host)).toEqual(before);
    expect(t.s.dirty).toBe(true);
  });

  it('a save that changed no layer writes none, and the same bytes twice', async () => {
    const was = [read(A), read(B), read('Ship.SoH')];
    let moves = 0;
    disk.after = () => void moves++;
    expect(await t.s.save()).toBe(true);
    expect(moves).toBe(1); // the design, with its companion inside
    expect([read(A), read(B), read('Ship.SoH')]).toEqual(was);
  });

  it('undo past a save, then save, writes the older pixels', async () => {
    const before = read(B);
    await paint(t.s.host, picture(2));
    await t.s.save();
    expect(read(B)).not.toEqual(before);
    await t.s.host.undo();
    await t.s.save();
    expect(read(B)).toEqual(before);
    await t.s.host.redo();
    expect(t.s.dirty).toBe(true);
    await t.s.save();
    expect(pixelsOf((await restart(ship())).s.host)).toEqual(picture(2));
  });

  it('Save As copies every layer, and the design in the old folder stays as it was', async () => {
    await paint(t.s.host, picture(2));
    const other = join(dir, 'b');
    mkdirSync(join(other, 'textures'), { recursive: true });
    writeFileSync(join(other, 'textures', 'Plate-layer-1.png'), picture(9)); // another design's
    main.saveAs.push(join(other, 'Copy.SoH'));
    const was = read(B);
    expect(await t.s.saveAs()).toBe(true);
    expect(t.s.dirty).toBe(false);
    expect(read(B)).toEqual(was);
    expect(new Uint8Array(readFileSync(join(other, 'textures', 'Plate-layer-1.png')))).toEqual(picture(9));
    const r = await restart(join(other, 'Copy.SoH'));
    expect(r.said).toEqual([]);
    expect([pixelsOf(r.s.host, 0), pixelsOf(r.s.host)]).toEqual([picture(1), picture(2)]);
    // And on from there: a stroke and an undone layer are written in the new folder.
    await paint(t.s.host, picture(3));
    expect(await t.s.save()).toBe(true);
    expect(read(B)).toEqual(was);
    expect(pixelsOf((await restart(join(other, 'Copy.SoH'))).s.host)).toEqual(picture(3));
  });

  it('in another folder a file with the same name and bytes as an undone layer is not ours to replace', async () => {
    const third = async (seed: number): Promise<unknown> => paint(t.s.host, picture(seed), 2);
    await t.s.host.edit('Add', [api.addLayer(paintedOf(t.s.host).id, { kind: 'image', png: picture(5) })]);
    await t.s.save();
    const C = layersOf(t.s.host)[2]!.file!;
    await t.s.host.undo();
    const other = join(dir, 'b');
    mkdirSync(join(other, 'textures'), { recursive: true });
    cpSync(at(C), join(other, C)); // someone's picture: the bytes our layer last had
    main.saveAs.push(join(other, 'Copy.SoH'));
    expect(await t.s.saveAs()).toBe(true);
    await t.s.host.redo();
    await third(6);
    expect(await t.s.save()).toBe(true);
    expect(new Uint8Array(readFileSync(join(other, C)))).toEqual(picture(5));
    expect(pixelsOf((await restart(join(other, 'Copy.SoH'))).s.host, 2)).toEqual(picture(6));
  });

  it('Save As when a layer file has gone writes it from memory, and so does a plain save', async () => {
    rmSync(at(A));
    expect(await t.s.save()).toBe(true);
    expect(existsSync(at(A))).toBe(true);
    rmSync(at(B));
    main.saveAs.push(join(dir, 'b', 'Copy.SoH'));
    mkdirSync(join(dir, 'b'));
    expect(await t.s.saveAs()).toBe(true);
    const r = await restart(join(dir, 'b', 'Copy.SoH'));
    expect(r.said).toEqual([]);
    expect(pixelsOf(r.s.host, 0)).toEqual(picture(1));
  });

  it('two designs in one folder with the same layer files keep their own paint', async () => {
    main.saveAs.push(at('Ship 2.SoH'));
    await t.s.saveAs();
    await paint(t.s.host, picture(2));
    await t.s.save();
    const one = await restart(ship());
    expect(one.said).toEqual([]);
    expect(pixelsOf(one.s.host)).not.toEqual(picture(2));
    expect(pixelsOf((await restart(at('Ship 2.SoH'))).s.host)).toEqual(picture(2));
  });

  it('a second save asked for during the first waits, and neither writes half a state', async () => {
    await paint(t.s.host, picture(2));
    const first = t.s.save();
    const edit = paint(t.s.host, picture(3));
    const second = t.s.save();
    expect(await first).toBe(true);
    await edit;
    expect(await second).toBe(true);
    expect(t.s.dirty).toBe(false);
    const r = await restart(ship());
    expect(r.said).toEqual([]);
    expect(pixelsOf(r.s.host)).toEqual(picture(3));
    expect(sheetOf(r.s.host)).toEqual(sheetOf(t.s.host));
  });

  it('a stroke during a save leaves the design unsaved, and the next save writes it', async () => {
    await paint(t.s.host, picture(2));
    let later: Promise<unknown> | null = null;
    disk.after = () => void (later ??= Promise.resolve(paint(t.s.host, picture(4))));
    expect(await t.s.save()).toBe(true);
    disk.after = null;
    await later;
    await settle();
    expect(t.s.dirty).toBe(true);
    expect(await t.s.save()).toBe(true);
    expect(pixelsOf((await restart(ship())).s.host)).toEqual(picture(4));
  });

  it('the page says it is saving while a painted design is saved', async () => {
    const seen: boolean[] = [];
    t.s.onState(() => void seen.push(t.s.saving));
    await paint(t.s.host, picture(2));
    const saving = t.s.save();
    await Promise.resolve();
    await Promise.resolve();
    expect(t.s.saving).toBe(true);
    await saving;
    expect(t.s.saving).toBe(false);
    expect(seen).toContain(true);
    expect(seen.at(-1)).toBe(false);
  });
});

describe("what can't be saved", () => {
  it('a layer file edited elsewhere stays, and the layer goes into a new file with a note', async () => {
    writeFileSync(at(B), picture(8));
    await paint(t.s.host, picture(2));
    expect(await t.s.save()).toBe(true);
    expect(read(B)).toEqual(picture(8));
    // The save looked at the file first, so the window knows another program saved it.
    expect(t.said).toEqual([TEXT.surface.paint.layerKept.outside(B, 'textures/Plate-layer-2 2.png')]);
    expect(t.s.dirty).toBe(false);
    expect(pixelsOf((await restart(ship())).s.host)).toEqual(picture(2));
    // The new file is this window's: the next save replaces it.
    await paint(t.s.host, picture(3));
    await t.s.save();
    expect(textures()).toEqual(['Plate-layer-1.png', 'Plate-layer-2 2.png', 'Plate-layer-2.png', 'plate.png']);
  });

  it('a file another program holds: the layer goes into a new file, and the note says why', async () => {
    await paint(t.s.host, picture(2));
    disk.refuse = (op, to) => (op === 'rename' && to === at(B) ? 'EPERM' : null);
    expect(await t.s.save()).toBe(true);
    expect(t.said.join(' ')).toContain('textures/Plate-layer-2 2.png');
    expect(t.s.dirty).toBe(false);
    disk.refuse = null;
    expect(pixelsOf((await restart(ship())).s.host)).toEqual(picture(2));
  });

  it('a folder that refuses the layers leaves them unsaved, says so, and the design counts as unsaved', async () => {
    await paint(t.s.host, picture(2));
    const was = read(B);
    disk.refuse = (op, to) => ((op === 'open' || op === 'writeFile') && to.includes('textures') ? 'EACCES' : null);
    expect(await t.s.save()).toBe(false);
    expect(t.said.join(' ')).toContain(B);
    expect(read(B)).toEqual(was);
    expect(t.s.dirty).toBe(true);
    disk.refuse = null;
    expect(await t.s.save()).toBe(true);
    expect(t.s.dirty).toBe(false);
    expect(pixelsOf((await restart(ship())).s.host)).toEqual(picture(2));
  });

  it.each([
    ['refused', (): void => void (disk.refuse = (_op, to) => (/Ship\.SoH/.test(to) ? 'ENOSPC' : null))],
    ['read-only', (): void => chmodSync(ship(), 0o444)],
    ['changed on disk', (): void => writeFileSync(ship(), plated(32).bytes)],
  ])('a design that is %s leaves every layer file as it was, and the paint unsaved', async (_why, spoil) => {
    await paint(t.s.host, picture(2));
    const was = [read(A), read(B)], names = readdirSync(at('textures')).sort();
    spoil();
    t.bridge.answers.push(2); // Cancel, where a question is asked
    expect(await t.s.save()).toBe(false);
    chmodSync(ship(), 0o666);
    expect([read(A), read(B)]).toEqual(was);
    expect(readdirSync(at('textures')).sort()).toEqual(names);
    expect(t.s.dirty).toBe(true);
    expect(pixelsOf(t.s.host)).toEqual(picture(2));
    disk.refuse = null;
    t.bridge.answers.push(0); // Save over
    expect(await t.s.save()).toBe(true);
    expect(pixelsOf((await restart(ship())).s.host)).toEqual(picture(2));
  });

  it("a design that can't be written keeps the paint unsaved, as only its companion names the layers", async () => {
    await t.s.host.edit('Add', [api.addLayer(paintedOf(t.s.host).id, { kind: 'image', png: picture(5) })]);
    disk.refuse = (op, to) => (op === 'rename' && to.endsWith('Ship.SoH') ? 'ENOSPC' : null);
    expect(await t.s.save()).toBe(false);
    expect(t.s.dirty).toBe(true);
    disk.refuse = null;
    expect(await t.s.save()).toBe(true);
    expect(t.s.dirty).toBe(false);
    expect(pixelsOf((await restart(ship())).s.host, 2)).toEqual(picture(5));
  });

  it('layers that cannot be drawn are said once for each design opened, not at every save', async () => {
    rmSync(at(B));
    const r = await restart(ship());
    expect(r.said).toHaveLength(1);
    expect(r.said[0]).toContain(B);
    r.said.length = 0;
    await r.s.host.edit('Rename', [api.renameTexture(paintedOf(r.s.host).id, 'Nose')]);
    await r.s.save();
    expect(r.said).toEqual([TEXT.surface.paint.lastSheet('Nose', `a layer file isn't loaded (${B})`)]);
    r.said.length = 0;
    await r.s.save();
    expect(r.said).toEqual([]);
  });

  it('layers of a newer kind are saved as they were read, and their files go along with Save As', async () => {
    const text = JSON.parse(textInside(ship())!) as { surface: { stacks: Record<string, { layers: Record<string, unknown>[] }> } };
    const stack = Object.values(text.surface.stacks)[0]!;
    stack.layers.push({ id: 'layer-9', name: 'Strips', kind: 'strips', deep: { file: 'textures/strips.png' }, visible: true, opacity: 1, blend: 'normal' });
    putInside(ship(), JSON.stringify(text));
    writeFileSync(at('textures/strips.png'), picture(6));
    const r = await restart(ship());
    const m = realMain(dir, join(base, 'settings-own'));
    const x = await m.tab(ship());
    mkdirSync(at('b'));
    m.saveAs.push(join(dir, 'b', 'Copy.SoH'));
    await x.s.host.edit('Rename', [api.renameTexture(paintedOf(x.s.host).id, 'Nose')]);
    expect(await x.s.saveAs()).toBe(true);
    expect(r.said.join(' ')).toContain('strips');
    expect(textures(join(dir, 'b'))).toEqual(['Plate-layer-1.png', 'Plate-layer-2.png', 'strips.png']);
    const after = JSON.parse(textInside(join(dir, 'b', 'Copy.SoH'))!) as typeof text;
    expect(Object.values(after.surface.stacks)[0]).toEqual(stack);
  });
});

describe('an edit still in the worker when a save or an open finishes', () => {
  const box = (): api.Edit => api.addPartOfType('Mesh', { faces: api.box([9, 0, 0], [12, 4, 4]) });
  /** Runs `act` with `edit` sent right after main answers `call`, its step held back until what `act` does next has been sent. */
  const meanwhile = async (call: 'write' | 'saveAsDialog' | 'textureSources', act: () => Promise<unknown>, edit: () => Promise<unknown>): Promise<void> => {
    const real = (t.bridge[call] as (...a: unknown[]) => Promise<unknown>).bind(t.bridge);
    let made: Promise<unknown> | null = null;
    (t.bridge as unknown as Record<string, unknown>)[call] = async (...a: unknown[]) => {
      const r = await real(...a);
      if (!made) {
        t.doc.holdPage();
        made = edit();
      }
      return r;
    };
    const acting = act();
    while (!made) await new Promise((r) => setTimeout(r, 1));
    await settle();
    t.doc.releasePage();
    await acting;
    await made;
    await settle();
  };
  /** The edit counts as unsaved, the state before it as saved, and the disk holds that one. */
  const onlyTheEditIsUnsaved = async (file = ship()): Promise<void> => {
    expect(t.s.dirty).toBe(true);
    const r = await restart(file, dir, [1]); // the saved design, where a recovery copy is offered
    expect(r.said).toEqual([]);
    await t.s.host.undo();
    expect(t.s.dirty).toBe(false);
    expect(r.s.host.design.parts.length).toBe(t.s.host.design.parts.length);
    expect(pixelsOf(r.s.host)).toEqual(pixelsOf(t.s.host));
    await t.s.host.redo();
    expect(t.s.dirty).toBe(true);
  };

  it.each([['a stroke', (): Promise<unknown> => paint(t.s.host, picture(4))], ['a part', (): Promise<unknown> => t.s.host.edit('Add', [box()])]])('%s is unsaved after a save that wrote a layer', async (_what, edit) => {
    await paint(t.s.host, picture(2));
    await meanwhile('write', () => t.s.save(), edit);
    await onlyTheEditIsUnsaved();
  });

  it('is unsaved after Revert loads the layers again', async () => {
    await paint(t.s.host, picture(2));
    await t.s.save();
    await meanwhile('textureSources', () => t.s.reload(), () => t.s.host.edit('Add', [box()]));
    await onlyTheEditIsUnsaved();
  });

  it('is unsaved after a save that wrote a new source image', async () => {
    const part = t.s.host.design.parts.at(-1)!.id;
    await t.s.host.edit('Texture', [api.applyTexture([{ part }] as never, { png: picture(3), file: 'textures/plain.png', name: 'Plain' } as never)]);
    await t.s.host.edit('Unwrap', [api.unwrap([{ part }])]);
    // The new sheet, and what the slot held before it: the edit has not read the texture's file, so that picture may be the only copy.
    expect(Object.keys(entryOf(t.s.host).unsaved ?? {})).toHaveLength(2);
    await meanwhile('write', () => t.s.save(), () => t.s.host.edit('Add', [box()]));
    expect(entryOf(t.s.host).unsaved).toBeUndefined();
    expect(t.s.dirty).toBe(true);
    await t.s.host.undo();
    expect(t.s.dirty).toBe(false);
  });

  it('is unsaved after a Save As that kept a source image under another name', async () => {
    await t.s.host.edit('Add', [api.addTexture({ png: picture(1), file: 'textures/plate.png' })]);
    const other = join(dir, 'b');
    mkdirSync(join(other, 'textures'), { recursive: true });
    writeFileSync(join(other, 'textures', 'plate.png'), picture(9));
    main.saveAs.push(join(other, 'Copy.SoH'));
    await meanwhile('saveAsDialog', () => t.s.saveAs(), () => t.s.host.edit('Add', [box()]));
    expect(entryOf(t.s.host).textures.some((x) => 'file' in x.source && x.source.file === 'textures/plate 2.png')).toBe(true);
    await onlyTheEditIsUnsaved(join(other, 'Copy.SoH'));
  });

  it('a stroke there when the worker is then lost is in the recovery copy', async () => {
    await paint(t.s.host, picture(2));
    await meanwhile('write', () => t.s.save(), () => paint(t.s.host, picture(4)));
    t.doc.loseWorker('out of memory');
    await settle();
    await t.keeper.settled();
    expect(pixelsOf((await restart(ship(), dir, [0])).s.host)).toEqual(picture(4));
  });
});

describe('a name used again while a save runs', () => {
  // The picture the slot held before the unwrap is kept as plain-relaid-1.png, so the new sheet is number 2.
  const source = 'textures/Plain-relaid-2.png';
  const bytesOf = (f: string): string => Buffer.from(read(f)).toString('base64');
  const unsavedOf = (x: Tab): Record<string, string> => (x.s.host.companion.surface?.unsaved ?? {}) as Record<string, string>;

  it('undoing and making another new source image during a save: each picture is on disk, under its own name', async () => {
    const h = t.s.host, part = h.design.parts.at(-1)!.id;
    writeFileSync(at('textures/plain.png'), picture(3));
    const unwrap = (o: object): Promise<unknown> => h.edit('Unwrap', [api.unwrap([{ part }], o as never)]);
    await h.edit('Texture', [api.applyTexture([{ part }] as never, { png: picture(3), file: 'textures/plain.png', name: 'Plain' } as never)]);
    await unwrap({});
    const first = unsavedOf(t)[source]!;
    const write = t.bridge.write.bind(t.bridge);
    t.bridge.write = async (...a: Parameters<typeof write>) => {
      t.bridge.write = write;
      const r = await write(...a);
      await h.undo();
      await unwrap({ method: 'face' });
      return r;
    };
    expect(await t.s.save()).toBe(true);
    // The save wrote the first picture; the second, of the same name, is still the design's alone.
    const second = unsavedOf(t)[source]!;
    expect(second).toBeDefined();
    expect(second).not.toBe(first);
    expect(t.s.dirty).toBe(true);
    expect(await t.s.save()).toBe(true);
    expect(t.s.dirty).toBe(false);
    expect(unsavedOf(t)).toEqual({});
    expect(bytesOf(source)).toBe(first);
    expect(bytesOf('textures/Plain-relaid-2 2.png')).toBe(second);
    const r = await restart(ship());
    expect(r.s.host.companion.surface!.textures.flatMap((x) => ('file' in x.source ? [x.source.file] : []))).toContain('textures/Plain-relaid-2 2.png');
  });

  it("an undo to the last saved state doesn't count as saved while another state is being written", async () => {
    await paint(t.s.host, picture(2));
    const write = t.bridge.write.bind(t.bridge);
    const said: boolean[] = [];
    t.bridge.write = async (...a: Parameters<typeof write>) => {
      const r = await write(...a);
      await t.s.host.undo();
      said.push(t.s.dirty, t.bridge.states.at(-1)!.dirty);
      return r;
    };
    expect(await t.s.save()).toBe(true);
    expect(said).toEqual([true, true]);
    expect(t.s.dirty).toBe(true);
    // A save that fails leaves the page as it would be without it.
    t.bridge.write = async () => ({ ok: false, cancelled: false, message: 'no' });
    await t.s.host.redo();
    expect(t.s.dirty).toBe(false);
    await paint(t.s.host, picture(4));
    expect(await t.s.save()).toBe(false);
    await t.s.host.undo();
    expect(t.s.dirty).toBe(false);
  });

  it("a worker lost before it has taken in what the save wrote: the design doesn't count as saved in between", async () => {
    const h = t.s.host;
    await paint(h, picture(2));
    const real = h.saveDone.bind(h);
    h.saveDone = (...a: Parameters<typeof real>) => {
      const r = real(...a);
      t.doc.loseWorker('gone');
      return r;
    };
    t.bridge.states.length = 0;
    await t.s.save();
    await settle();
    await t.s.keepMine();
    expect(t.bridge.states.length).toBeGreaterThan(0);
    expect(t.bridge.states.filter((x) => !x.dirty)).toEqual([]);
    expect(pixelsOf(t.s.host)).toEqual(picture(2));
    expect(await t.s.save()).toBe(true);
    expect(t.s.dirty).toBe(false);
  });
});

describe('Save As beside the design, then painting on', () => {
  /** Keeps the look at the other companions from reading the original's: its time is up before, or the file is in use. */
  const unread = (how: string): void => {
    if (how === 'in use') {
      disk.refuse = (op, p) => (op === 'open' && p.endsWith('Ship.SoH') ? 'EBUSY' : null);
      return;
    }
    let late = 0;
    const now = performance.now.bind(performance);
    vi.spyOn(performance, 'now').mockImplementation(() => now() + late);
    disk.look = (op, p) => {
      if (op === 'lstat' && p.endsWith('A.drydock.json')) late += 5000;
    };
  };

  it.each(['out of time', 'in use'])("the original's layer file stays as it is when its companion isn't read (%s)", async (how) => {
    writeFileSync(at('A.drydock.json'), '{}');
    await paint(t.s.host, picture(2));
    expect(await t.s.save()).toBe(true);
    const was = read(B);
    unread(how);
    main.saveAs.push(at('Variation.SoH'));
    expect(await t.s.saveAs()).toBe(true);
    await paint(t.s.host, picture(5));
    expect(await t.s.save()).toBe(true);
    expect(read(B)).toEqual(was);
    expect(t.said).toEqual([TEXT.surface.paint.layerKept.shared(B, 'textures/Plate-layer-2 2.png')]);
    // The new file is this design's own: one more save adds none.
    const files = textures();
    await paint(t.s.host, picture(6));
    expect(await t.s.save()).toBe(true);
    expect(textures()).toEqual(files);
    disk.look = null;
    disk.refuse = null;
    const r = await restart(ship());
    expect([r.said, pixelsOf(r.s.host)]).toEqual([[], picture(2)]);
    expect(pixelsOf((await restart(at('Variation.SoH'))).s.host)).toEqual(picture(6));
  });

  it.each(['out of time', 'in use'])("so does it when the Save As itself has paint to write (%s)", async (how) => {
    writeFileSync(at('A.drydock.json'), '{}');
    await paint(t.s.host, picture(2));
    expect(await t.s.save()).toBe(true);
    const was = read(B);
    await paint(t.s.host, picture(5));
    unread(how);
    main.saveAs.push(at('Variation.SoH'));
    expect(await t.s.saveAs()).toBe(true);
    expect(read(B)).toEqual(was);
  });
});

describe('Save As to another folder', () => {
  const other = (): string => join(dir, 'b');
  const there = (f: string): Uint8Array => new Uint8Array(readFileSync(join(other(), f)));
  const taken = (files: Record<string, Uint8Array>): void => {
    mkdirSync(join(other(), 'textures'), { recursive: true });
    for (const [f, b] of Object.entries(files)) writeFileSync(join(other(), f), b);
  };
  /** The file the last texture of the list names. */
  const sourceOf = (x: Tab): string => (x.s.host.companion.surface!.textures.at(-1)!.source as { file: string }).file;
  const apply = (n: number, file: string): Promise<unknown> =>
    t.s.host.edit('Texture', [api.applyTexture([{ part: t.s.host.design.parts.at(-1)!.id }] as never, { png: picture(n), file, name: 'P' } as never)]);

  it.each(['while main writes', 'before it takes in the move'])('a worker lost %s: no layer counts as on disk, and the next save names no file of another design', async (when) => {
    taken({ [A]: picture(90), [B]: picture(91) });
    await paint(t.s.host, picture(2));
    main.saveAs.push(join(other(), 'Copy.SoH'));
    if (when === 'while main writes') {
      const ask = t.bridge.saveAsDialog.bind(t.bridge);
      t.bridge.saveAsDialog = async (...a: Parameters<typeof ask>) => {
        const r = await ask(...a);
        t.doc.loseWorker('gone');
        return r;
      };
    } else {
      const h = t.s.host, real = h.saveDone.bind(h);
      h.saveDone = (...a: Parameters<typeof real>) => {
        const r = real(...a);
        t.doc.loseWorker('gone');
        return r;
      };
    }
    await t.s.saveAs();
    await settle();
    await t.s.keepMine();
    expect(t.s.path).toBe(join(other(), 'Copy.SoH'));
    expect(t.s.dirty).toBe(true);
    expect(t.s.host.held.onDisk).toEqual([]);
    expect(await t.s.save()).toBe(true);
    expect(t.s.dirty).toBe(false);
    expect([there(A), there(B)]).toEqual([picture(90), picture(91)]);
    const r = await restart(join(other(), 'Copy.SoH'));
    expect(r.said).toEqual([]);
    expect([pixelsOf(r.s.host, 0), pixelsOf(r.s.host)]).toEqual([picture(1), picture(2)]);
  });

  it.each(['free', 'taken'])('the source images an undo brings back go along, the name there being %s', async (name) => {
    writeFileSync(at('textures/p0.png'), picture(70));
    await apply(70, 'textures/p0.png');
    await t.s.save();
    writeFileSync(at('textures/p1.png'), picture(71));
    await t.s.host.edit('Replace', [api.replaceTextureImage(t.s.host.companion.surface!.textures.at(-1)!.id, picture(71), { file: 'textures/p1.png' })]);
    expect(sourceOf(t)).toBe('textures/p1.png');
    taken(name === 'taken' ? { 'textures/p0.png': picture(99) } : {});
    main.saveAs.push(join(other(), 'Copy.SoH'));
    expect(await t.s.saveAs()).toBe(true);
    const to = name === 'taken' ? 'textures/p0 2.png' : 'textures/p0.png';
    expect(t.said).toEqual(name === 'taken' ? [TEXT.surface.renamedOnCopy('textures/p0.png', to)] : []);
    expect(t.s.dirty).toBe(false);
    if (name === 'taken') expect(there('textures/p0.png')).toEqual(picture(99));
    await t.s.host.undo();
    expect(sourceOf(t)).toBe(to);
    expect(there(to)).toEqual(picture(70));
    expect(await t.s.save()).toBe(true);
    expect(sourceOf(await restart(join(other(), 'Copy.SoH')))).toBe(to);
  });

  it.each(['another picture', 'the very picture of the new image'])('a name that is a file in one state and a new image in another, with %s under it there: each state keeps its own', async (what) => {
    const h = t.s.host, part = h.design.parts.at(-1)!.id;
    const texture = (): { id: string } => h.companion.surface!.textures.at(-1)!;
    const unsaved = (): Record<string, string> => (h.companion.surface!.unsaved ?? {}) as Record<string, string>;
    writeFileSync(at('textures/plain.png'), picture(3));
    await apply(3, 'textures/plain.png');
    await h.edit('Unwrap', [api.unwrap([{ part }])]);
    const f = sourceOf(t);
    expect(Object.keys(unsaved()).sort()).toEqual([f, 'textures/plain-relaid-1.png'].sort()); // the new sheet, and what the slot held before it
    expect(await t.s.save()).toBe(true);
    const first = read(f);
    // The texture takes another source, which leaves the name free, and the next unwrap uses it for a new image.
    await h.edit('Replace', [api.replaceTextureImage(texture().id, picture(3), { file: 'textures/plain.png' })]);
    await h.edit('Unwrap', [api.unwrap([{ part }], { method: 'face' } as never)]);
    expect(sourceOf(t)).toBe(f);
    const second = new Uint8Array(Buffer.from(unsaved()[f]!, 'base64'));
    expect(second).not.toEqual(first);
    taken({ [f]: what === 'another picture' ? picture(99) : second });
    main.saveAs.push(join(other(), 'Copy.SoH'));
    expect(await t.s.saveAs()).toBe(true);
    expect(t.s.dirty).toBe(false);
    expect(there(sourceOf(t))).toEqual(second);
    expect(there(sourceOf(await restart(join(other(), 'Copy.SoH'))))).toEqual(second);
    await h.undo();
    await h.undo();
    expect(there(sourceOf(t))).toEqual(first);
  });
});

describe('layers edited while they load', () => {
  it.each(['removed', 'replaced'])('one %s meanwhile is there after Undo, with its paint, and its file is still the one a save replaces', async (how) => {
    const was = pixelsOf(t.s.host);
    const sources = t.bridge.textureSources.bind(t.bridge);
    let did = false;
    t.bridge.textureSources = async (f: readonly string[]) => {
      if (!did) {
        did = true;
        const h = t.s.host, id = paintedOf(h).id, l = layersOf(h)[1]!.id;
        await h.edit('Edit', [how === 'removed' ? api.removeLayer(id, l) : api.setLayerImage(id, l, picture(5))]);
      }
      return sources(f);
    };
    expect(await t.s.reload()).toBe(true);
    await t.s.host.undo();
    expect(pixelsOf(t.s.host)).toEqual(was);
    expect(t.s.dirty).toBe(false);
    expect(t.said).toEqual([]);
    await paint(t.s.host, picture(6));
    expect(await t.s.save()).toBe(true);
    expect(read(B)).toEqual(picture(6));
    expect(t.said).toEqual([]);
  });

  it('one removed meanwhile whose file is missing is said, as what Undo would bring back', async () => {
    rmSync(at(B));
    const sources = t.bridge.textureSources.bind(t.bridge);
    let did = false;
    t.bridge.textureSources = async (f: readonly string[]) => {
      if (!did) {
        did = true;
        await t.s.host.edit('Remove', [api.removeLayer(paintedOf(t.s.host).id, layersOf(t.s.host)[1]!.id)]);
      }
      return sources(f);
    };
    await t.s.reload();
    expect(t.said).toHaveLength(1);
    expect(t.said[0]).toMatch(/^If you bring the layer back with Undo, Plate shows its last committed sheet/);
    expect(t.said[0]).toContain(B);
  });
});

describe('a companion in the folder that may name anything', () => {
  it('costs one new file for each layer, once, and not one for each save', async () => {
    writeFileSync(at('Odd.drydock.json'), '{"name":"\\u00e9", broken');
    const r = await restart(ship());
    for (let i = 0; i < 4; i++) {
      await paint(r.s.host, picture(10 + i));
      expect(await r.s.save()).toBe(true);
    }
    expect(textures()).toEqual(['Plate-layer-1.png', 'Plate-layer-2 2.png', 'Plate-layer-2.png', 'plate.png']);
    expect(read('textures/Plate-layer-2 2.png')).toEqual(picture(13));
    expect(r.said).toEqual([TEXT.surface.paint.layerKept.shared(B, 'textures/Plate-layer-2 2.png')]);
    // A design that does name the new file keeps it, as it always did.
    writeFileSync(at('Two.drydock.json'), textInside(ship())!);
    await paint(r.s.host, picture(20));
    await r.s.save();
    expect(read('textures/Plate-layer-2 2.png')).toEqual(picture(13));
    expect(read('textures/Plate-layer-2 3.png')).toEqual(picture(20));
  });
});

describe('a painted design an older release moved (its own output, core-rs/test/fixtures/older-release)', () => {
  const NOTE = /^The layers of Plate aren't shown on the ship: slot 2, where its sheet was, holds another texture now\..*put Plate on its faces again to show them\.$/;
  it.each(['swap', 'pack'])('%s: opening says so, a stroke and a save leave the other texture as it was and say so, and putting it on its faces mends it', async (kind) => {
    const there = join(dir, kind);
    cpSync(new URL(`../../core-rs/test/fixtures/older-release/${kind}`, import.meta.url), there, { recursive: true });
    const r = await restart(join(there, 'Ship.SoH'));
    expect(r.said).toEqual([expect.stringMatching(NOTE)]);
    expect(r.s.dirty).toBe(false);
    r.said.length = 0;
    const why = api.misplacedLayers(r.s.host.design, r.s.host.companion)[0]!.why;
    const sheets = (): (string | null)[] => r.s.host.design.palette.map((p) => (p.image ? sha(p.image) : null));
    const was = sheets();
    await paint(r.s.host, picture(77));
    expect(await r.s.save()).toBe(true);
    expect(sheets()).toEqual(was);
    expect(r.said).toEqual([TEXT.surface.paint.lastSheet('Plate', why), TEXT.companion.takenIn('Ship.drydock.json', 'Ship.drydock.json.old')]);
    // The stroke is in the layer's file, and shows once the texture is on its faces again.
    r.said.length = 0;
    const first = r.s.host.design.parts[0]!.id;
    await r.s.host.edit('Apply', [api.applyTexture([{ part: first }] as never, paintedOf(r.s.host).id)]);
    expect(await r.s.save()).toBe(true);
    expect(r.said).toEqual([]);
    const again = await restart(join(there, 'Ship.SoH'));
    expect(again.said).toEqual([]);
    expect(pixelsOf(again.s.host)).toEqual(picture(77));
    expect(api.misplacedLayers(again.s.host.design, again.s.host.companion)).toEqual([]);
  });
});

describe('a save that leaves something unsaved', () => {
  const refusals = [
    ['the folder refuses the layer', (op: string, to: string): string | null => ((op === 'open' || op === 'writeFile') && to.includes('textures') ? 'EACCES' : null)],
    ['the design is refused', (op: string, to: string): string | null => (op === 'rename' && to.endsWith('Ship.SoH') ? 'ENOSPC' : null)],
  ] as const;
  const stroke = async (): Promise<void> => {
    await t.s.host.edit('Add', [api.addLayer(paintedOf(t.s.host).id, { kind: 'image', png: picture(5) })]);
    await paint(t.s.host, picture(2));
  };
  const id = 1 as never;

  it.each(refusals)('%s: closing the tab with Save keeps it open, and nothing is lost', async (_what, refuse) => {
    await stroke();
    await t.keeper.tick();
    disk.refuse = refuse;
    main.answers.push(0); // Save
    expect(await main.h.closeTabAttempt(id)).toBe('keep');
    await t.keeper.settled();
    expect(t.s.dirty).toBe(true);
    expect(t.said).not.toEqual([]);
    expect(existsSync(at('Ship.recovery.SoH'))).toBe(true);
    disk.refuse = null;
    main.answers.push(0);
    expect(await main.h.closeTabAttempt(id)).toBe('close');
    const r = await restart(ship());
    expect([1, 2].map((n) => pixelsOf(r.s.host, n))).toEqual([picture(2), picture(5)]);
  });

  it.each(refusals)('%s: closing the window or quitting keeps it, and opening another design stays on this one', async (_what, refuse) => {
    await stroke();
    disk.refuse = refuse;
    main.answers.push(0);
    expect(await main.h.closeWindowAttempt(1 as never, () => undefined)).toBe('keep');
    writeFileSync(at('Other.SoH'), plated().bytes);
    t.bridge.answers.push(0); // Save, in the page's own question
    expect(await t.s.openPath(at('Other.SoH'))).toBe(false);
    expect(t.s.path).toBe(ship());
    t.bridge.answers.push(0);
    expect(await t.s.newDesign()).toBe(false);
    expect(t.s.dirty).toBe(true);
    expect(layersOf(t.s.host)).toHaveLength(3);
  });

  it.each(refusals)('%s: main never hears that the design is saved, and the recovery copy holds the paint', async (_what, refuse) => {
    await stroke(); // no copy made yet
    const told: boolean[] = [];
    const tell = t.bridge.setDocumentState.bind(t.bridge);
    t.bridge.setDocumentState = (s) => (told.push(s.dirty), tell(s));
    disk.refuse = refuse;
    expect(await t.s.save()).toBe(false);
    disk.refuse = null;
    await settle();
    await t.keeper.settled();
    expect(told).not.toContain(false);
    const r = await restart(ship(), dir, [0]);
    expect([1, 2].map((n) => pixelsOf(r.s.host, n))).toEqual([picture(2), picture(5)]);
  });

  it.each([1, 2, 3])('a recovery copy refused %i times in a row, wherever it goes, leaves the last whole one, which gives its paint back, and a notice says so', async (times) => {
    await paint(t.s.host, picture(2));
    await settle();
    await t.keeper.tick();
    expect(t.notices).toEqual([]);
    disk.refuse = (op, to) => (op === 'rename' && to.endsWith('.recovery.SoH') ? 'ENOSPC' : null);
    for (let n = 0; n < times; n++) {
      await paint(t.s.host, picture(3 + n));
      await settle();
      await t.keeper.tick();
    }
    disk.refuse = null;
    expect(t.notices.length).toBeGreaterThan(0);
    for (const n of t.notices) expect(n).toBe(TEXT.recovery.notKept('Ship'));
    const r = await restart(ship(), dir, [0]);
    expect(r.said).toEqual([]);
    expect(pixelsOf(r.s.host)).toEqual(picture(2));
  });

  it('a Save As that leaves paint unwritten has a recovery copy in the new place', async () => {
    await stroke();
    mkdirSync(at('b'));
    main.saveAs.push(join(dir, 'b', 'Copy.SoH'));
    disk.refuse = refusals[0][1];
    expect(await t.s.saveAs()).toBe(false);
    disk.refuse = null;
    await settle();
    await t.keeper.settled();
    expect(existsSync(join(dir, 'b', 'Copy.recovery.SoH'))).toBe(true);
  });

  it('deck names whose design is refused keep the tab open too', async () => {
    await t.s.host.companionEdit(api.setPartName(t.s.host.design.parts.at(-1)!.id, 'Nose'));
    disk.refuse = refusals[1][1];
    main.answers.push(0);
    expect(await main.h.closeTabAttempt(id)).toBe('keep');
    expect(t.s.dirty).toBe(true);
    disk.refuse = null;
    main.answers.push(0);
    expect(await main.h.closeTabAttempt(id)).toBe('close');
  });

  it("a new source image that can't be written keeps the tab open", async () => {
    const part = t.s.host.design.parts.at(-1)!.id;
    await t.s.host.edit('Texture', [api.applyTexture([{ part }] as never, { png: picture(3), file: 'textures/plain.png', name: 'Plain' } as never)]);
    await t.s.host.edit('Unwrap', [api.unwrap([{ part }])]);
    disk.refuse = refusals[0][1];
    main.answers.push(0);
    expect(await main.h.closeTabAttempt(id)).toBe('keep');
    expect(Object.keys(entryOf(t.s.host).unsaved ?? {})).toHaveLength(2); // the new sheet, and what the slot held before it
    disk.refuse = null;
    main.answers.push(0);
    expect(await main.h.closeTabAttempt(id)).toBe('close');
  });

  it('an edit made while a close waits for its save is asked about', async () => {
    await paint(t.s.host, picture(2));
    let later: Promise<unknown> | null = null;
    disk.after = () => void (later ??= paint(t.s.host, picture(4)));
    main.answers.push(0, 2); // Save, then Cancel
    expect(await main.h.closeTabAttempt(id)).toBe('keep');
    disk.after = null;
    await later;
    expect(main.asked).toHaveLength(2);
    expect(t.s.dirty).toBe(true);
  });
});

describe('a received design', () => {
  /** A design from elsewhere whose companion names `file` as a layer, with `hash` for it. */
  const received = async (file: string, hash: string | null): Promise<Tab> => {
    const c = textInside(ship())!.split(B).join(file);
    const o = JSON.parse(c) as { surface: { stacks: Record<string, { layers: { file?: string; sha256?: string }[] }> } };
    for (const s of Object.values(o.surface.stacks)) for (const l of s.layers) if (l.file === file) {
      if (hash === null) delete l.sha256;
      else l.sha256 = hash;
    }
    putInside(at('Got.SoH'), JSON.stringify(o), ship());
    return restart(at('Got.SoH'));
  };

  it.each([
    ['no hash', null], ['a wrong hash', 'a'.repeat(64)], ['the right hash', sha(picture(7))],
  ])("names the user's own picture, of the layers' size, with %s: it is shown, and never replaced", async (_what, hash) => {
    const mine = 'textures/mine.png';
    writeFileSync(at(mine), picture(7));
    let r = await received(mine, hash);
    expect(pixelsOf(r.s.host)).toEqual(picture(7));
    expect(r.said.join(' ').includes(mine)).toBe(hash !== sha(picture(7)));
    expect(r.s.dirty).toBe(false);
    // Saved with nothing painted, then opened again, painted and saved: opening never makes the record good.
    for (let i = 0; i < 2; i++) {
      expect(await r.s.save()).toBe(true);
      r = await restart(at('Got.SoH'));
    }
    await paint(r.s.host, picture(2));
    r.said.length = 0;
    expect(await r.s.save()).toBe(true);
    expect(read(mine)).toEqual(picture(7));
    const again = await restart(at('Got.SoH'));
    expect(again.said).toEqual([]);
    expect(pixelsOf(again.s.host)).toEqual(picture(2));
    expect(textures().filter((f) => f.startsWith('mine'))).toEqual(['mine-layer-1.png', 'mine.png']);
  });

  it('a layer saved under a new name says so', async () => {
    writeFileSync(at('textures/mine.png'), picture(7));
    const r = await received('textures/mine.png', sha(picture(7)));
    expect(r.said).toEqual([]);
    await paint(r.s.host, picture(2));
    await r.s.save();
    expect(r.said).toEqual([TEXT.surface.paint.layerKept.notOurs('textures/mine.png', 'textures/mine-layer-1.png')]);
  });

  it('brings a textures folder that is a link: nothing in it is read, by opening or by Save As', async () => {
    const outside = join(base, 'outside');
    cpSync(at('textures'), outside, { recursive: true });
    writeFileSync(join(outside, 'mine-layer-1.png'), picture(7));
    const r0 = await received('textures/mine-layer-1.png', null);
    r0.s.dispose();
    rmSync(at('textures'), { recursive: true });
    symlinkSync(outside, at('textures'), 'junction');
    const m = realMain(dir, join(base, 'settings-own'));
    const r = await m.tab(at('Got.SoH'));
    await settle();
    expect(entryOf(r.s.host).pixels).toBeUndefined();
    expect(r.said.join(' ')).toContain('textures/mine-layer-1.png');
    mkdirSync(at('b'));
    m.saveAs.push(join(dir, 'b', 'Copy.SoH'));
    await r.s.saveAs();
    expect(existsSync(join(dir, 'b', 'textures')) ? readdirSync(join(dir, 'b', 'textures')) : []).toEqual([]);
    // Main's own handler, whatever the page asks for.
    expect(await textureSourcesHandler({ designPath: ship(), projectRoot: null }, [A, 'textures/plate.png'])).toEqual({});
    expect((await layersToWrite(dir, join(dir, 'b'), false, [{ file: A, sha256: sha(picture(1)) }])).need).toEqual([A]);
  });

  it('many layers of one picture cross to the page a file at a time, and take the room of one tile', async () => {
    const text = JSON.parse(textInside(ship())!) as { surface: { stacks: Record<string, { size: number[]; layers: Record<string, unknown>[] }> } };
    const st = Object.values(text.surface.stacks)[0]!;
    st.size = [256, 256];
    const flat = rgba(256, 256, new Uint8Array(256 * 256 * 4).fill(255));
    st.layers = [1, 2, 3].map((n) => ({ ...st.layers[0], id: `layer-${n}`, file: `textures/flat-layer-${n}.png`, sha256: sha(flat) }));
    for (const n of [1, 2, 3]) writeFileSync(at(`textures/flat-layer-${n}.png`), flat);
    putInside(at('Got.SoH'), JSON.stringify(text), ship());
    const r = await restart(at('Got.SoH'));
    expect(r.said).toEqual([]);
    const loads = r.doc.server.sent.filter((e) => e.type === 'stepped' && e.data?.pixels.length);
    expect(loads.map((e) => (e.type === 'stepped' ? e.data!.pixels.length : 0))).toEqual([1, 1, 1]);
    const worker = (r.doc.server.raw as unknown as { host: api.CheckHost }).host.document!.companion.surface!.pixels!;
    expect(new Set(Object.values(worker).flatMap((x) => x.tiles)).size).toBe(1);
    for (const x of Object.values(entryOf(r.s.host).pixels!)) expect(new Set(x.tiles).size).toBe(1);
  });

  it('names paths out of the textures folder: nothing is read or written there', async () => {
    writeFileSync(at('secret.png'), picture(7));
    for (const file of ['secret.png', '../secret.png', 'textures/../secret.png', 'textures/con.png']) {
      const r = await received(file, sha(picture(7)));
      expect(r.s.host.companion.surface?.pixels?.[file], file).toBeUndefined();
      await r.s.save();
      expect(read('secret.png')).toEqual(picture(7));
    }
  });

  it('carries unsaved layers as a recovery copy does: none is read, and it says so', async () => {
    const text = api.writeCompanion(t.s.host.companion, { unsaved: true, recovery: true, layers: [A, B] });
    expect(text).toContain('unsavedLayers');
    putInside(at('Got.recovery.SoH'), text.split('Plate-layer').join('Other-layer'), ship());
    const r = await restart(at('Got.recovery.SoH'));
    expect(r.said.join(' ')).toContain("isn't a recovery copy on Drydock's record");
    expect(r.s.host.companion.surface!.pixels).toBeUndefined();
    expect(textures()).not.toContain('Other-layer-1.png');
  });

  it('main takes no layer from the page on trust: a bad name, a bad picture and a malformed list are refused', async () => {
    const save = (layers: unknown) => t.bridge.write(ship(), read('Ship.SoH'), true, { text: textInside(ship()), overExisting: '{}', unreadable: false, layers } as never);
    const names = textures();
    for (const layers of [[{ file: '../x.png', sha256: null, png: picture(2) }], [{ file: 'textures/con.png', sha256: null, png: picture(2) }], [{ file: 'textures/new.png', sha256: null, png: picture(2) }], [{ file: B, sha256: null, png: new Uint8Array(40) }], 'x', [null], [{ file: 5 }]]) {
      const r = await save(layers);
      expect(r.ok).toBe(true);
      expect(textures()).toEqual(names);
    }
    expect(existsSync(at('x.png'))).toBe(false);
  });
});

describe('a companion that could not be read when the design was opened', () => {
  const companion = 'Ship.drydock.json';
  /** Opens the design, last saved by an older Drydock, with the companion beside it locked by another program, or holding a text of a newer version. */
  const unread = async (how: string, file = ship(), answers: number[] = []): Promise<Tab> => {
    asOlder(ship());
    if (how === 'newer') writeFileSync(at(companion), JSON.stringify({ ...JSON.parse(readFileSync(at(companion), 'utf8')), drydock: 99 }));
    else {
      disk.look = (op, path) => {
        if (op === 'readFile' && path.endsWith(companion)) throw Object.assign(new Error('EBUSY: refused'), { code: 'EBUSY' });
      };
    }
    const x = await restart(file, dir, answers);
    disk.look = null;
    return x;
  };
  /** A picture of the user's on the plate with two paint layers, whose files get the very names the old companion's have. */
  const painted = async (x: Tab): Promise<void> => {
    const part = x.s.host.design.parts.at(-1)!.id;
    await x.s.host.edit('Texture', [api.applyTexture([{ part }] as never, { png: picture(7), file: 'textures/plate.png', name: 'Plate' } as never)]);
    await startLayers(x.s.host);
    await paint(x.s.host, picture(8));
    expect(layersOf(x.s.host).map((l) => l.file)).toEqual([A, B]);
  };
  const files = (): Uint8Array[] => [read(companion), read(A), read(B), read('textures/plate.png')];

  it.each(['locked', 'newer'])('a lost worker, a reopen and a save leave it and its layers as they are (%s)', async (how) => {
    const x = await unread(how);
    const was = files();
    await painted(x);
    x.doc.loseWorker('out of memory');
    await settle();
    x.doc.loseWorker('again');
    await settle();
    await x.keeper.settled();
    expect(pixelsOf(x.s.host)).toEqual(picture(8)); // what the page showed is still there
    expect(await x.s.save()).toBe(false); // its paint is in no file
    expect(files()).toEqual(was);
    expect(textures()).toEqual(['Plate-layer-1.png', 'Plate-layer-2.png', 'plate.png']);
  });

  it.each([['locked', 'the page'], ['newer', 'the page'], ['locked', 'the worker'], ['newer', 'the worker']])('a recovery copy restored, or opened by itself, and saved leaves it too (%s, made by %s)', async (how, by) => {
    const x = await unread(how);
    const was = files();
    await painted(x);
    if (by === 'the page') {
      x.doc.loseWorker('out of memory');
      await settle();
      await x.keeper.settled();
    } else await x.keeper.tick();
    expect(textInside(at('Ship.recovery.SoH'))).toBe(NOTES_UNREAD);
    const own = await restart(at('Ship.recovery.SoH'), dir, [0]); // Save over the file there
    expect(own.said).toContain(TEXT.recovery.openedWithoutNotes);
    await own.s.host.edit('Mesh', [api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [4, 4, 4]) })]);
    expect(await own.s.saveTo(ship())).toBe(true);
    expect(files()).toEqual(was);
  });

  /** The ship's own file with its block of notes changed at byte `at` to `to`: 11 makes it a newer Drydock's, 40 damages it. */
  const spoilInside = (at: number, to: number): Uint8Array => {
    const file = read('Ship.SoH');
    file[splitSoh(file).design.length + at] = to;
    writeFileSync(ship(), file);
    return splitSoh(file).block!;
  };

  it("a recovery copy opened by itself and saved over its ship leaves a newer Drydock's notes inside it", async () => {
    const notes = spoilInside(11, 9);
    const x = await restart(ship());
    await painted(x);
    await x.keeper.tick();
    const own = await restart(at('Ship.recovery.SoH'), dir, [0]);
    expect(await own.s.saveTo(ship())).toBe(true);
    expect(splitSoh(read('Ship.SoH')).block).toEqual(notes);
    expect(own.said).toContain(TEXT.companion.leftInside(ship(), false));
  });

  it('that ship locked as the copy is saved over it: nothing is written', async () => {
    spoilInside(11, 9);
    const x = await restart(ship());
    await painted(x);
    await x.keeper.tick();
    const own = await restart(at('Ship.recovery.SoH'), dir, [0]);
    const was = read('Ship.SoH');
    const real = own.s.host.saveBegin.bind(own.s.host);
    // The page's first look at the file is over once the save is begun with main.
    own.s.host.saveBegin = async (...a) => {
      const begun = await real(...a);
      disk.look = (op, path) => {
        if (op === 'readFile' && path === ship()) throw Object.assign(new Error('EBUSY: refused'), { code: 'EBUSY' });
      };
      return begun;
    };
    expect(await own.s.saveTo(ship())).toBe(false);
    disk.look = null;
    expect(read('Ship.SoH')).toEqual(was);
  });

  describe('with the copies on this PC', () => {
    const withCopies = async (answers: number[] = []): Promise<{ x: Tab; copies: CompanionCopies }> => {
      const settings = join(base, 'settings-copies');
      const x = await realMain(dir, settings, { copies: true }).tab(ship(), answers);
      await settle();
      return { x, copies: new CompanionCopies(join(settings, 'companions')) };
    };

    it('a ship only opened has its notes there, and a save without notes leaves them there', async () => {
      const text = textInside(ship());
      const { x, copies } = await withCopies();
      await vi.waitFor(async () => expect((await copies.find(ship()))?.text).toBe(text));
      x.doc.server.saveText = async () => Promise.reject(new Error('no memory'));
      await paint(x.s.host, picture(2));
      x.bridge.answers.push(0); // Save without them
      expect(await x.s.save()).toBe(false);
      expect(textInside(ship())).toBeNull();
      expect((await copies.find(ship()))?.text).toBe(text);
      expect(x.said).toEqual(expect.arrayContaining([TEXT.companion.savedWithout(ship()), TEXT.companion.goneKept(ship(), null)]));
    });

    it('damaged notes are kept as they are before the save writes over them', async () => {
      const notes = spoilInside(40, 0x55);
      const { x, copies } = await withCopies();
      expect(await x.s.save()).toBe(true);
      const kept = readdirSync(copies.dir).filter((n) => n.endsWith('.block'));
      expect(kept).toHaveLength(1);
      expect(new Uint8Array(readFileSync(join(copies.dir, kept[0]!)))).toEqual(notes);
      expect(x.said).toContain(TEXT.companion.goneKept(ship(), join(copies.dir, kept[0]!)));
    });
  });

  it.each([['locked', 'another folder'], ['newer', 'another folder'], ['locked', 'another name']])('Save As writes the session\'s own paint where there is no companion, and says what is not in it (%s, to %s)', async (how, where) => {
    const x = await unread(how);
    const was = files();
    await painted(x);
    const to = where === 'another name' ? at('Copy.SoH') : at('b/Ship.SoH');
    mkdirSync(join(to, '..'), { recursive: true });
    const steps = x.s.host.undoLabel;
    x.said.length = 0;
    expect(await x.s.saveTo(to).catch(() => false)).toBe(true);
    expect(x.s.dirty).toBe(false);
    expect(x.said).toContain(TEXT.companion.begunAnew(to, at(companion)));
    expect(files()).toEqual(was);
    expect(x.s.host.undoLabel).toBe(steps);
    const r = await restart(to, where === 'another name' ? dir : join(to, '..'));
    expect(r.said).toEqual([]);
    expect([pixelsOf(r.s.host, 0), pixelsOf(r.s.host)]).toEqual([picture(7), picture(8)]);
    // It is the design's own companion from here on: undo is whole, a lost worker keeps it, and a plain save writes it.
    await x.s.host.undo();
    await x.s.host.redo();
    await paint(x.s.host, picture(3));
    x.doc.loseWorker('out of memory');
    await settle();
    expect(await x.s.save()).toBe(true);
    expect(pixelsOf((await restart(to, where === 'another name' ? dir : join(to, '..'))).s.host)).toEqual(picture(3));
    expect(files()).toEqual(was);
  });

  it('Save As over another design puts the session\'s own companion in place of that one, paint and all', async () => {
    const x = await unread('locked');
    const was = files();
    await painted(x);
    const other = at('b/Ship.SoH'), theirs = at(`b/${companion}`);
    mkdirSync(join(other, '..'));
    cpSync(ship(), other);
    cpSync(at(companion), theirs);
    expect(await x.s.saveTo(other)).toBe(true);
    expect(x.said).toEqual(expect.arrayContaining([TEXT.companion.othersRenamed(companion, `${companion}.old`), TEXT.companion.begunAnew(other, at(companion))]));
    expect(x.s.dirty).toBe(false);
    const r = await restart(other, at('b'));
    expect([pixelsOf(r.s.host, 0), pixelsOf(r.s.host)]).toEqual([picture(7), picture(8)]);
    expect(files()).toEqual(was);
  });

  it('a save over the very file that could not be read leaves it, and the session\'s paint counts as unsaved', async () => {
    const x = await unread('locked');
    const was = files();
    expect(await x.s.save()).toBe(true); // nothing of the session's own yet
    await painted(x);
    x.said.length = 0;
    expect(await x.s.save()).toBe(false);
    expect(x.said).toContain(TEXT.companion.leftAloneUnsaved(at(companion)));
    expect(x.s.dirty).toBe(true);
    expect(files()).toEqual(was);
  });

  it('a core that can\'t begin one anew is told on: the design is saved, and counts as unsaved', async () => {
    const x = await unread('locked');
    await painted(x);
    const real = x.s.host.saveBegin.bind(x.s.host);
    x.s.host.saveBegin = (include) => real(include);
    const other = at('b/Ship.SoH');
    mkdirSync(join(other, '..'));
    expect(await x.s.saveTo(other).catch(() => false)).toBe(false);
    expect(x.said.join(' ')).toContain(TEXT.companion.sessionNotKept(at('b/Ship.SoH')));
    expect(x.s.dirty).toBe(true);
  });

  it('Restore reads the file beside the design again: still locked it stays as it is, and free again its paint is back', async () => {
    const x = await unread('locked');
    const was = files();
    await painted(x);
    await x.keeper.tick();
    const copy = read('Ship.recovery.SoH');
    const still = await unread('locked', ship(), [0]);
    expect(await still.s.save()).toBe(true);
    expect(files()).toEqual(was);
    writeFileSync(at('Ship.recovery.SoH'), copy);
    const free = await restart(ship(), dir, [0]);
    expect(pixelsOf(free.s.host, 0)).toEqual(picture(1));
  });
});

describe('what Claude is told of unsaved changes', () => {
  /** Whether the tab shows unsaved changes, and whether the tools' session tells of them. */
  const both = async (x: Tab): Promise<[boolean, boolean]> => {
    await settle();
    return [x.s.dirty, (x.doc.server.raw as unknown as { session: Session }).session.unsaved];
  };
  const [clean, unsaved] = [[false, false], [true, true]];

  it('is what the tab shows: after an open with paint, a move of the 3D cursor, a stroke, a save and an undo past it', async () => {
    const r = await restart(ship());
    expect(await both(r)).toEqual(clean);
    await r.s.host.setCursor([1, 2, 3]);
    expect(await both(r)).toEqual(clean);
    await paint(r.s.host, picture(2));
    expect(await both(r)).toEqual(unsaved);
    await r.s.host.undo();
    expect(await both(r)).toEqual(clean);
    await r.s.host.redo();
    expect(await r.s.save()).toBe(true);
    expect(await both(r)).toEqual(clean);
    await r.s.host.undo();
    expect(await both(r)).toEqual(unsaved);
    await r.s.host.redo();
    expect(await both(r)).toEqual(clean);
  });

  it('is told of a restored recovery copy until it is saved, and once no state counts as the one on disk', async () => {
    await paint(t.s.host, picture(2));
    await t.keeper.tick();
    const r = await restart(ship(), dir, [0]); // Restore
    expect(await both(r)).toEqual(unsaved);
    expect(await r.s.save()).toBe(true);
    expect(await both(r)).toEqual(clean);
    r.s.host.saved = null; // as when a layer's file is found gone
    expect(await both(r)).toEqual(unsaved);
  });
});

describe('recovery of paint', () => {
  it('a crash after a stroke brings the stroke back', async () => {
    await paint(t.s.host, picture(2));
    await t.keeper.tick();
    const r = await restart(ship(), dir, [0]); // Restore
    expect(r.s.dirty).toBe(true);
    expect(pixelsOf(r.s.host)).toEqual(picture(2));
    expect(pixelsOf(r.s.host, 0)).toEqual(picture(1)); // from its file
    expect(r.said).toEqual([]);
    expect(await r.s.save()).toBe(true);
    // Its own files, replaced in place: the restored window loaded them as layers.
    expect(textures()).toEqual(['Plate-layer-1.png', 'Plate-layer-2.png', 'plate.png']);
    expect(pixelsOf((await restart(ship())).s.host)).toEqual(picture(2));
  });

  describe("an older Drydock's copy, whose companion is in a file beside it that is locked", () => {
    const notes = 'Ship.recovery.drydock.json';
    const [RESTORE, OPEN_SAVED, AGAIN, WITHOUT] = [0, 1, 0, 1];
    /** Paint in a copy, and its companion refused the next `times` times it is read. */
    const lockedFor = async (times: number): Promise<Uint8Array[]> => {
      await paint(t.s.host, picture(2));
      await t.keeper.tick();
      asOlder(at('Ship.recovery.SoH'));
      let left = times;
      disk.look = (op, path) => {
        if (op === 'readFile' && path.endsWith(notes) && left-- > 0) throw Object.assign(new Error('EBUSY: refused'), { code: 'EBUSY' });
      };
      return [read('Ship.recovery.SoH'), read(notes)];
    };

    it('Restore says so, and Try again brings the paint once it is free', async () => {
      await lockedFor(2);
      const r = await restart(ship(), dir, [RESTORE, AGAIN, AGAIN]);
      expect(r.bridge.questions.map((q) => q.buttons.length)).toEqual([3, 3, 3]);
      expect(r.bridge.questions[1]!.message).toBe(TEXT.recovery.notesUnread('Ship', 'EBUSY'));
      expect(pixelsOf(r.s.host)).toEqual(picture(2));
      expect(r.said).toEqual([]);
      expect(await r.s.save()).toBe(true);
      await r.keeper.settled();
      expect(existsSync(at(notes))).toBe(false); // read, restored and saved: the copy has done its work
    });

    it.each([['restored without it', [RESTORE, WITHOUT]], ['the saved design opened', [OPEN_SAVED]]])('no save or close deletes it (%s), and the next open offers it whole', async (_how, answers) => {
      const was = await lockedFor(1);
      const r = await restart(ship(), dir, answers);
      expect(r.said).toContain(TEXT.recovery.copyStays);
      await r.s.host.edit('Mesh', [api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [4, 4, 4]) })]);
      await r.keeper.tick();
      expect(await r.s.save()).toBe(true);
      await r.keeper.discard();
      await r.keeper.settled();
      expect([read('Ship.recovery.SoH'), read(notes)]).toEqual(was);
      const next = await restart(ship(), dir, [RESTORE]);
      expect(pixelsOf(next.s.host)).toEqual(picture(2));
    });

    it('Cancel opens nothing and leaves it', async () => {
      const was = await lockedFor(1);
      const r = await restart(ship(), dir, [RESTORE, 2]);
      expect(r.s.host.design.parts.length).toBe(0);
      expect([read('Ship.recovery.SoH'), read(notes)]).toEqual(was);
    });

    it('the copy opened by itself is not deleted by its save either', async () => {
      const was = await lockedFor(1);
      const r = await restart(at('Ship.recovery.SoH'));
      expect(r.said.join(' ')).toContain(TEXT.companion.unread(at(notes), 'EBUSY'));
      expect(await r.s.saveTo(at('Other.SoH'))).toBe(true);
      await r.keeper.settled();
      expect([read('Ship.recovery.SoH'), read(notes)]).toEqual(was);
    });
  });

  it('a copy not on record loads no pixels', async () => {
    await paint(t.s.host, picture(2));
    await t.keeper.tick();
    rmSync(join(base, 'settings-own', 'recovery-trust.json'));
    const r = await restart(ship(), dir, [0]);
    expect(pixelsOf(r.s.host)).not.toEqual(picture(2));
    expect(r.said.join(' ')).toContain("isn't a recovery copy on Drydock's record");
  });

  it('a design never saved keeps every layer in its copy', async () => {
    const x = await main.tab();
    await x.s.host.edit('Mesh', [api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [4, 4, 4]) })]);
    const part = x.s.host.design.parts.at(-1)!.id;
    await x.s.host.edit('Texture', [api.applyTexture([{ part }] as never, { png: picture(1), file: 'textures/plate.png', name: 'Plate' } as never)]);
    await startLayers(x.s.host);
    await paint(x.s.host, picture(3));
    await x.keeper.tick();
    const copy = x.keeper.onDisk!;
    expect(copy).toMatch(/\(unsaved\)\.recovery\.SoH$/);
    const r = await restart(copy);
    expect([pixelsOf(r.s.host, 0), pixelsOf(r.s.host)]).toEqual([picture(1), picture(3)]);
    expect(r.said).toEqual([]);
  });

  it('a lost worker gets the paint back from the page, the recovery copy holds it, and the save after replaces our files', async () => {
    await paint(t.s.host, picture(2));
    t.doc.loseWorker('out of memory');
    await settle();
    await t.keeper.settled();
    expect(pixelsOf(t.s.host)).toEqual(picture(2));
    expect(pixelsOf(t.s.host, 0)).toEqual(picture(1));
    const r = await restart(ship(), dir, [0]);
    expect(pixelsOf(r.s.host)).toEqual(picture(2));
    // A second loss before any step, then a save: still there, and only the painted layer is written.
    t.doc.loseWorker('again');
    await settle();
    expect(await t.s.save()).toBe(true);
    expect(textures()).toEqual(['Plate-layer-1.png', 'Plate-layer-2.png', 'plate.png']);
    expect(pixelsOf((await restart(ship())).s.host)).toEqual(picture(2));
  });

  it('a worker lost during a save loses no paint', async () => {
    await paint(t.s.host, picture(2));
    let lost = false;
    disk.after = () => {
      if (!lost) t.doc.loseWorker('out of memory');
      lost = true;
    };
    await t.s.save().catch(() => false);
    disk.after = null;
    await settle();
    expect(pixelsOf(t.s.host)).toEqual(picture(2));
    expect(await t.s.save()).toBe(true);
    expect(pixelsOf((await restart(ship())).s.host)).toEqual(picture(2));
  });

  it.each([['no copy made yet', false], ['an earlier copy there', true]])('a crash between any two writes of a save: the design or its recovery copy is whole, the old state or the new (%s)', async (_what, earlier) => {
    await t.s.host.edit('Add', [api.addLayer(paintedOf(t.s.host).id, { kind: 'image', png: picture(5) })]);
    await paint(t.s.host, picture(2));
    await paint(t.s.host, picture(3), 0);
    const want = [0, 1, 2].map((n) => pixelsOf(t.s.host, n));
    const was = [picture(1), pixelsOf((await restart(ship(), dir, [1])).s.host)];
    if (earlier) {
      // A copy from before the last stroke is there already, as every minute and a half makes one.
      await t.s.host.undo();
      await t.keeper.tick();
      await t.s.host.redo();
    }
    const stops: string[] = [];
    disk.after = () => {
      // The disk as a crash just now would leave it, with the settings that hold the trust record.
      const copy = join(base, `stop-${stops.length}`);
      stops.push(copy);
      cpSync(dir, join(copy, 'project'), { recursive: true });
      cpSync(join(base, 'settings-own'), join(copy, 'settings'), { recursive: true });
      // The record names its copies by their full path.
      const record = join(copy, 'settings', 'recovery-trust.json');
      if (existsSync(record)) {
        const o = JSON.parse(readFileSync(record, 'utf8')) as Record<string, string>;
        const from = process.platform === 'win32' ? dir.toLowerCase() : dir, to = process.platform === 'win32' ? join(copy, 'project').toLowerCase() : join(copy, 'project');
        writeFileSync(record, JSON.stringify(Object.fromEntries(Object.entries(o).map(([k, v]) => [k.replace(from, to), v]))));
      }
    };
    expect(await t.s.save()).toBe(true);
    disk.after = null;
    expect(stops.length).toBeGreaterThan(5);
    /** What the user has after the crash at `stop`, answering the offer of a copy, if one is made, with `answer`. */
    const after = async (stop: string, answer: number): Promise<string> => {
      const m = realMain(join(stop, 'project'), join(stop, 'settings'));
      const x = await m.tab(join(stop, 'project', 'Ship.SoH'), [answer]);
      await settle();
      const got = layersOf(x.s.host).map((_l, i) => pixelsOf(x.s.host, i));
      const is = (state: (Uint8Array | null)[]): boolean => got.length === state.length && got.every((p, i) => p !== null && Buffer.from(p).equals(Buffer.from(state[i]!)));
      const offered = x.bridge.questions.length > 0;
      const missing = got.filter((p) => p === null).length;
      // Nothing the design names is missing without a word.
      expect(missing === 0 || x.said.length > 0, stop).toBe(true);
      x.s.dispose();
      return `${is(want) ? 'new' : is(was) ? 'old' : missing ? 'missing' : 'mixed'}${offered && answer === 0 ? ' from the copy' : ''}`;
    };
    const outcomes: string[] = [];
    for (const stop of stops) {
      // Each choice on a copy of its own: opening the saved design deletes the recovery copy.
      cpSync(stop, `${stop}-b`, { recursive: true });
      const restored = await after(stop, 0);
      const saved = restored.endsWith('from the copy') ? await after(`${stop}-b`, 1) : restored;
      expect([restored, saved].some((x) => /^(new|old)/.test(x)), `${stop}: ${restored}, ${saved}`).toBe(true);
      // Restoring never finds a layer gone: the copy's own paint is trusted whichever side of a write Drydock stopped on.
      expect(restored, stop).not.toMatch(/^missing/);
      outcomes.push(`${restored} / ${saved}`);
    }
    if (process.env['SHOW_STOPS']) console.log(outcomes.join('\n'));
    expect(outcomes.at(-1)).toMatch(/^new/);
  });

  it('a design folder moved after a crash restores with its paint: the copy is known by its text', async () => {
    await paint(t.s.host, picture(2));
    await t.keeper.tick();
    const moved = join(base, 'moved');
    cpSync(dir, moved, { recursive: true });
    const m = realMain(moved, join(base, 'settings-own'));
    const r = await m.tab(join(moved, 'Ship.SoH'), [0]);
    await settle();
    expect(pixelsOf(r.s.host)).toEqual(picture(2));
    expect(r.said).toEqual([]);
  });

  it('a crash between the layers and the design: opening the saved design claims no cause, and says the sheet may be older', async () => {
    const was = read('Ship.SoH');
    await paint(t.s.host, picture(2));
    await t.s.save();
    writeFileSync(ship(), was);
    const r = await restart(ship());
    expect(r.said).toEqual(api.layerNotes([{ file: B, texture: 'Plate', why: 'changed' }], ['Plate']));
    expect(r.said.join(' ')).not.toContain('outside Drydock');
    expect(pixelsOf(r.s.host)).toEqual(picture(2));
    expect(r.s.dirty).toBe(false);
  });

  it('a lost worker with much unsaved paint: the new worker packs the copy, not the page', async () => {
    const p = plated(1024);
    writeFileSync(at('Big.SoH'), p.bytes);
    writeFileSync(at('Big.drydock.json'), p.text);
    const x = await main.tab(at('Big.SoH'));
    await startLayers(x.s.host);
    // No tile twice: what repeats is packed once, and wouldn't be much.
    const busy = rgba(1024, 1024, Uint8Array.from({ length: 1024 * 1024 * 4 }, (_, i) => (i % 4 === 3 ? 255 : Math.imul(i >> 2, 2654435761) >>> 24)));
    await paint(x.s.host, busy);
    x.doc.loseWorker('out of memory');
    expect(x.bridge.recovered).toEqual([]);
    await settle();
    await x.keeper.settled();
    expect(x.bridge.recovered).toEqual([null]);
    const r = await restart(at('Big.SoH'), dir, [0]);
    expect(pixelsOf(r.s.host)).toEqual(busy);
  });

  it('closing with Don\'t save leaves the files as the last save left them', async () => {
    const was = [read(A), read(B), read('Ship.SoH')];
    await paint(t.s.host, picture(2));
    await t.keeper.tick();
    expect(existsSync(at('Ship.recovery.SoH'))).toBe(true);
    await t.keeper.discard();
    expect([read(A), read(B), read('Ship.SoH')]).toEqual(was);
    expect(existsSync(at('Ship.recovery.SoH'))).toBe(false);
  });
});

describe('the import and the layers', () => {
  it("a layer's own PNG picked as a new texture is kept under another name, and the layers open again", async () => {
    const r = await (t.bridge.placeTexture('Plate-layer-1.png', read(A), undefined, api.layerFiles(t.s.host.companion)) as unknown as Promise<{ ok: true; file: string }>);
    expect(r).toMatchObject({ ok: true, file: 'textures/Plate-layer-1 2.png' });
    await t.s.host.edit('Add', [api.addTexture({ png: read(A), file: r.file })]);
    expect(await t.s.save()).toBe(true);
    const x = await restart(ship());
    expect(x.said).toEqual([]);
    expect(Object.values(entryOf(x.s.host).stacks!)[0]!.unknown).toBeUndefined();
  });
});
