// SPDX-License-Identifier: MIT
// Copy and paste of parts (renderer/actions/clip-actions.ts, main/app-clipboard.ts): Ctrl+C puts a clip of the
// selected parts on main's app clipboard, which every window reads, and Ctrl+V pastes it with its box center on the
// window's 3D cursor as one undo step, the pasted parts selected.
import { mkdtempSync, rmSync } from 'node:fs';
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
import type { MenuItemConstructorOptions } from 'electron';
import { clipFromPage } from '../src/main/app-clipboard';
import { menuTemplate } from '../src/main/menu';
import { copyClip, pasteEdit, registerClipActions, wholeProps, type ClipDeps } from '../src/renderer/actions/clip-actions';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { searchEntries } from '../src/renderer/actions/search';
import { duplicateEdits } from '../src/renderer/view/context-menu';
import type { DocumentHost } from '../src/renderer/worker-host';
import { CHANNELS, type ClipData } from '../src/shared/ipc';
import { KEYMAP } from '../src/shared/keys';
import { NO_PROPS } from '../src/shared/prop-menu';
import { TEXT } from '../src/shared/text';
import { encodePng } from '../../../tools/test/png';
import { loopDoc, settle } from './helpers/loop-host';

const noWatch: Watcher = () => () => undefined;

/** A window with one tab, both numbered `n`, as main makes them: the model first, then the handlers. */
function addOne(h: Handlers, tabs: TabModel, n: number): void {
  tabs.addWindow(asWin(n));
  tabs.addTab(asWin(n), asTab(n));
  h.addWindow(asWin(n), { from: null });
  h.addTab(asTab(n), asWin(n), null);
}
/** Closes addOne's window as main does: the tab first, then the window. */
function dropOne(h: Handlers, tabs: TabModel, n: number): void {
  h.removeTab(asTab(n));
  tabs.removeTab(asTab(n));
  h.removeWindow(asWin(n));
  tabs.removeWindow(asWin(n));
}

/** Four parts: 1 and 2 Hull boxes, 3 and 4 Mesh boxes, part 4 with every face on palette slot 4, which holds an image. */
function ship(name = 'Ship'): api.Design {
  const onSlot = (faces: readonly api.Face[], slot: number): api.Face[] =>
    faces.map((f) => ({ ...f, attr: Uint8Array.from([0x02, slot]) }) as api.Face);
  const png = encodePng(2, 2, new Uint8Array(12).fill(200));
  return api.applyEdits(api.newDesign('spacecraft', name), [
    api.setPaletteSlot(4, { texLibId: 0, image: png, imageName: 'red' }),
    api.addPartOfType('Hull', { faces: api.box([-10, -10, -2], [10, 10, 8]) }),
    api.addPartOfType('Hull', { faces: api.box([20, 0, 0], [22, 2, 2]) }),
    api.addPartOfType('Mesh', { faces: api.box([0, 0, 10], [2, 2, 12]) }),
    api.addPartOfType('Mesh', { faces: onSlot(api.box([4, 0, 10], [6, 4, 12]), 4) }),
  ]).design;
}

/** The center of the box round part `id`'s faces. */
function centerOf(d: api.Design, id: number): number[] {
  const ps = (api.getPart(d, id)?.faces ?? []).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos)));
  return [0, 1, 2].map((i) => (Math.min(...ps.map((p) => p[i]!)) + Math.max(...ps.map((p) => p[i]!))) / 2);
}

describe('the clipboard between windows', () => {
  let base: string;
  beforeEach(() => {
    base = mkdtempSync(join(tmpdir(), 'drydock-clip-'));
  });
  afterEach(() => rmSync(base, { recursive: true, force: true }));

  it('a clip outlives the window it came from', async () => {
    const clipboard = new AppClipboard();
    const tabs = new TabModel();
    const deps: HandlerDeps = {
      settings: new SettingsStore(join(base, 'settings')),
      registry: new WindowRegistry(),
      tabs,
      platform: process.platform,
      documentsDir: () => base,
      newGuard: () => new FileGuard({ watch: noWatch }),
      dialogs: { open: async () => null, openFolder: async () => null, saveAs: async () => null, ask: async (_id, q) => q.cancelId },
      windows: { create: () => undefined, openTab: () => undefined, focusTab: () => undefined, closeTab: () => undefined, setTitle: () => undefined, send: () => undefined },
      clipboard,
    };
    const h = createHandlers(deps);
    addOne(h, tabs, 1);
    addOne(h, tabs, 2);
    expect(h.clipPaste(asTab(2))).toBeNull();
    const clip = copyClip(ship(), api.EMPTY_COMPANION, [3, 4], 'Ship', false);
    expect(await h.clipCopy(asTab(1), clip)).toBe(true);
    dropOne(h, tabs, 1);
    const got = h.clipPaste(asTab(2));
    expect(got?.bytes).toEqual(clip.bytes);
    expect(got).toMatchObject({ parts: 2, from: 'Ship' });
    // Something that isn't a clip, or one past 64 MiB, is refused and the clip stays.
    expect(await h.clipCopy(asTab(2), { bytes: 'no', parts: 1, from: 'x' })).toBe(false);
    expect(await h.clipCopy(asTab(2), { bytes: new Uint8Array(64 * 1024 * 1024 + 1), parts: 1, from: 'Big' })).toBe(false);
    expect(h.clipPaste(asTab(2))?.from).toBe('Ship');
  });

  it('every window is told when the clipboard fills, so its F3 can light Paste', async () => {
    const clipboard = new AppClipboard();
    const tabs = new TabModel();
    const sent: { id: number; channel: string; payload: unknown }[] = [];
    const h = createHandlers({
      settings: new SettingsStore(join(base, 'settings')),
      registry: new WindowRegistry(),
      tabs,
      platform: process.platform,
      documentsDir: () => base,
      newGuard: () => new FileGuard({ watch: noWatch }),
      dialogs: { open: async () => null, openFolder: async () => null, saveAs: async () => null, ask: async (_id, q) => q.cancelId },
      windows: { create: () => undefined, openTab: () => undefined, focusTab: () => undefined, closeTab: () => undefined, setTitle: () => undefined, send: (id, channel, payload) => void sent.push({ id, channel, payload }) },
      clipboard,
    });
    addOne(h, tabs, 1);
    addOne(h, tabs, 2);
    expect(h.clipHeld(asTab(1))).toBe(false);
    expect(await h.clipCopy(asTab(1), copyClip(ship(), api.EMPTY_COMPANION, [1], 'Ship', false))).toBe(true);
    expect(sent.filter((m) => m.channel === CHANNELS.clipChanged)).toEqual([
      { id: 1, channel: CHANNELS.clipChanged, payload: true },
      { id: 2, channel: CHANNELS.clipChanged, payload: true },
    ]);
    // A window opened later asks once.
    addOne(h, tabs, 3);
    expect(h.clipHeld(asTab(3))).toBe(true);
  });
});

describe('copy and paste', () => {
  it("copyClip holds exactly the selected parts; pasteEdit puts the clip's center on the cursor", () => {
    const d = ship();
    const clip = copyClip(d, api.EMPTY_COMPANION, [3, 4], 'Ship', false);
    expect(clip.parts).toBe(2);
    expect(clip.from).toBe('Ship');
    const loaded = api.loadDesign(clip.bytes);
    expect(loaded.parts.map((p) => p.id)).toEqual([3, 4]);
    const center = api.clipCenter(loaded);
    const cursor: api.Vec3 = [10, 0, 0];
    const e = pasteEdit(clip, cursor, { design: d, companion: api.EMPTY_COMPANION }, false).edit;
    expect(e.op).toBe('pasteParts');
    expect(e.args[1]).toEqual(api.translation([cursor[0] - center[0], cursor[1] - center[1], cursor[2] - center[2]]));
  });

  /** A registry with the clip actions over a host that applies its edits, and a clipboard held here. */
  function setup(o: { selected?: number[]; design?: api.Design; cursor?: api.Vec3; held?: ClipData | null; refuse?: boolean } = {}) {
    const said: { text: string; kind?: string; title?: string }[] = [];
    const host = {
      design: o.design ?? ship(),
      companion: api.EMPTY_COMPANION,
      cursor: o.cursor ?? ([30, 40, 50] as api.Vec3),
      steps: [] as string[],
      edit: async (label: string, edits: readonly api.Edit[]) => {
        const r = api.applyEdits(host.design, edits);
        host.design = r.design;
        host.steps.push(label);
        return r.change;
      },
    };
    let held: ClipData | null = o.held ?? null;
    const calls = { selected: [] as (readonly number[])[], acted: 0 };
    const d: ClipDeps = {
      host: () => host as never,
      selected: () => o.selected ?? [],
      name: () => host.design.name ?? 'Untitled',
      copy: async (c) => {
        if (o.refuse) return false;
        held = c;
        return true;
      },
      paste: async () => held,
      hasClip: () => held !== null,
      dirty: () => false,
      select: (ids) => void calls.selected.push(ids),
      status: (text, kind, title) => void said.push({ text, ...(kind ? { kind } : {}), ...(title ? { title } : {}) }),
      acted: () => void calls.acted++,
    };
    const r = new ActionRegistry({ status: (t) => void said.push({ text: t }), busy: () => false });
    registerClipActions(r, d);
    const run = async (id: 'object.copy' | 'object.paste'): Promise<boolean> => {
      const ran = r.run(id, 'object');
      for (let i = 0; i < 10; i++) await new Promise((res) => setTimeout(res, 0));
      return ran;
    };
    return { r, host, said, calls, run, get held() { return held; } };
  }

  it('Ctrl+C copies the selected parts, and needs some; it adds no undo step', async () => {
    const none = setup();
    expect(none.r.available('object.copy', 'object')).toBe(TEXT.menu.needsParts);
    expect(await none.run('object.copy')).toBe(false);
    expect(none.held).toBeNull();
    const s = setup({ selected: [3, 4] });
    expect(await s.run('object.copy')).toBe(true);
    expect(s.held?.parts).toBe(2);
    expect(api.loadDesign(s.held!.bytes).parts.map((p) => p.id)).toEqual([3, 4]);
    expect(s.host.steps).toEqual([]);
    expect(s.said.at(-1)).toMatchObject({ text: TEXT.clip.copied(2), kind: 'note' });
    // A clip main won't hold (past 64 MiB) says so.
    const big = setup({ selected: [1], refuse: true });
    await big.run('object.copy');
    expect(big.said.at(-1)).toMatchObject({ text: TEXT.clip.tooBig, kind: 'problem' });
  });

  it('Ctrl+V with nothing copied is grayed with its reason, so F3 and the menu agree, and makes no step', async () => {
    const s = setup();
    expect(s.r.available('object.paste', 'object')).toBe(TEXT.clip.empty);
    expect(await s.run('object.paste')).toBe(false);
    expect(s.said.at(-1)?.text).toBe(TEXT.clip.empty);
    expect(s.host.steps).toEqual([]);
  });

  it("a paste core leaves empty (a berth onto a locked one) says nothing was pasted, with core's reason", async () => {
    const src = api.applyEdits(api.newDesign('spacecraft', 'Berths'), [api.addPartOfType('BerthCapt', { at: [5, 5, 0], facing: [1, 0, 0] })]).design;
    const target = api.applyEdits(api.newDesign('spacecraft', 'Target'), [
      api.addPartOfType('BerthCapt', { at: [0, 0, 0], facing: [0, 1, 0] }),
      api.setPartFlags([1], { locked: true }),
    ]).design;
    const s = setup({ held: copyClip(src, api.EMPTY_COMPANION, [1], 'Berths', false), design: target });
    await s.run('object.paste');
    expect(s.calls.selected).toEqual([]);
    const last = s.said.at(-1)!;
    expect(last.kind).toBe('warning');
    expect(last.text).toContain('hidden or locked');
    expect(last.text).not.toContain(TEXT.clip.pasted(0, 'Berths').slice(0, 12));
  });

  it('Ctrl+V pastes with the box center on the 3D cursor, one undo step, and selects the pasted parts', async () => {
    const from = setup({ selected: [3] });
    await from.run('object.copy');
    const cursor: api.Vec3 = [30, 40, 50];
    const s = setup({ held: from.held, cursor, design: ship('Other') });
    await s.run('object.paste');
    expect(s.host.steps).toEqual([TEXT.clip.step(1)]);
    expect(s.host.design.parts.map((p) => p.id)).toEqual([1, 2, 3, 4, 5]);
    centerOf(s.host.design, 5).forEach((x, i) => expect(x).toBeCloseTo(cursor[i]!, 9));
    // The faces keep their bytes but for the move: the same normals, so nothing to relight.
    expect(api.staleNormalCorners(api.getPart(s.host.design, 5)!.faces)).toBe(0);
    expect(s.calls.selected).toEqual([[5]]);
    expect(s.said.at(-1)?.text).toBe(TEXT.clip.pasted(1, 'Ship'));
    expect(s.calls.acted).toBeGreaterThan(0);
  });

  it("a paste carries the clip's texture into a slot of the target, and core's notes go to the status bar", async () => {
    const from = setup({ selected: [4] });
    await from.run('object.copy');
    // The target's slot 4 holds another image, so the copied one goes to a free slot.
    const other = api.applyEdits(api.newDesign('spacecraft', 'Other'), [
      api.setPaletteSlot(4, { texLibId: 0, image: encodePng(2, 2, new Uint8Array(12).fill(10)), imageName: 'blue' }),
      api.addPartOfType('Hull', { faces: api.box([-1, -1, -1], [1, 1, 1]) }),
    ]).design;
    const s = setup({ held: from.held, design: other });
    await s.run('object.paste');
    expect(s.host.steps).toEqual([TEXT.clip.step(1)]);
    const slots = api.slotsOfPart(s.host.design, 2);
    expect(slots).toHaveLength(1);
    expect(slots[0]).not.toBe(4);
    expect(api.slotReport(s.host.design)[slots[0]!]).toMatchObject({ kind: 'custom' });
    const last = s.said.at(-1)!;
    expect(last.text).not.toBe(TEXT.clip.pasted(1, 'Ship'));
    expect(last.text.startsWith(TEXT.clip.pasted(1, 'Ship').slice(0, -1))).toBe(true);
    expect(s.calls.selected).toEqual([[2]]);
  });

  it("a paste core refuses shows core's words and changes nothing", async () => {
    const s = setup({ held: { bytes: new Uint8Array([1, 2, 3]), parts: 1, from: 'Broken' } });
    await s.run('object.paste');
    expect(s.host.steps).toEqual([]);
    expect(s.said.at(-1)?.kind).toBe('problem');
    expect(s.said.at(-1)?.text.length).toBeGreaterThan(0);
    expect(s.calls.selected).toEqual([]);
  });

  it('copy and paste are object mode actions: edit mode has none', () => {
    const s = setup({ selected: [1], held: copyClip(ship(), api.EMPTY_COMPANION, [1], 'Ship', false) });
    expect(s.r.available('object.copy', 'edit')).toBeNull();
    expect(s.r.available('object.paste', 'edit')).toBeNull();
    expect(s.r.available('object.paste', 'object')).toBe(true);
  });
});

// ---- the prop library (prop library plan, Task 11): a copy of whole props in the library tab pastes linked in a design;
// anything else pastes plain with the reason; Paste as Plain Copy always plain; Duplicate Linked of a placed prop.

const typeOf = (p: api.Part): string => api.partTypeName(p.type);
const newIds = (before: api.Design, after: api.Design): number[] => {
  const had = new Set(before.parts.map((p) => p.id));
  return after.parts.map((p) => p.id).filter((id) => !had.has(id));
};

/**
 * The plan's library fixture, this file's own copy: `table` (three Mesh parts and one Hull part, two palette slots
 * used), `terminal` (one Mesh part with a lit face), and `door` (two rooms 1.5 ft apart, addDoorBetween's door with its
 * doorway void, walk path and lining; the prop holds the door and its tied helpers, not the rooms), with a library key
 * holding the three props.
 */
function library(): { design: api.Design; companion: api.Companion; keys: Record<string, string>; members: Record<string, number[]>; bytes: Uint8Array; text: string } {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Props') as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-test', next: 1, props: {} } } } as never);
  const add = (e: api.Edit): number => {
    const before = doc.design as unknown as api.Design;
    doc.apply(api.commandOf(e) as never);
    return newIds(before, doc.design as unknown as api.Design)[0]!;
  };
  const table = [
    add(api.addPartOfType('Mesh', { faces: api.box([0, 0, 2.5], [4, 2, 3]) })),
    add(api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.3, 0.3, 2.5]) })),
    add(api.addPartOfType('Mesh', { faces: api.box([3.7, 0, 0], [4, 0.3, 2.5]) })),
    add(api.addPartOfType('Hull', { faces: api.box([0, 1.7, 0], [4, 2, 2.5]) })),
  ];
  doc.apply(api.commandOf(api.setFaceAttributes(table[1]!, 'all', { texIndex: 2 })) as never);
  const terminal = add(api.addPartOfType('Mesh', { faces: api.box([10, 0, 0], [11, 1, 4]) }));
  doc.apply(api.commandOf(api.setFaceAttributes(terminal, [0], { selfIllumination: 1 })) as never);
  const back = add(api.addRoom({ box: [[0, 20, 0], [20, 36, 12]] }, { name: 'Bridge' }));
  const front = add(api.addRoom({ box: [[21.5, 20, 0], [41.5, 36, 12]] }, { name: 'Hold' }));
  doc.apply(api.commandOf(api.addDoorBetween(back, front, { center: [20.75, 28, 4] })) as never);
  const door = (doc.design as unknown as api.Design).parts.find((p) => typeOf(p) === 'Door')!.id;
  const ce = (e: api.CompanionEdit) => api.commandOfCompanionEdit(e) as never;
  doc.apply(ce(api.makeProp('Table', table)));
  doc.apply(ce(api.makeProp('Terminal', [terminal])));
  doc.apply(ce(api.makeProp('Door', [door])));
  const companion = doc.companion as unknown as api.Companion;
  const design = doc.design as unknown as api.Design;
  const props = api.libraryOf(companion)!.props;
  const keys = Object.fromEntries(Object.entries(props).map(([k, p]) => [p.name, k]));
  const members = Object.fromEntries(Object.values(props).map((p) => [p.name, Object.values(p.members)]));
  return { design, companion, keys, members, bytes: api.saveDesign(design), text: api.writeCompanion(companion) };
}

/** A design with rooms Mess [0,0,0]-[20,16,12] and Galley [21.5,0,0]-[41.5,16,12], open in a page over the two workers. */
async function roomsHost(): Promise<DocumentHost> {
  const d = api.applyEdits(api.newDesign('spacecraft', 'Target'), [
    api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Mess' }),
    api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Galley' }),
  ]).design;
  const { host } = await loopDoc().open(api.saveDesign(d), null);
  await settle();
  return host;
}

/** The box round parts `ids` of `d`. */
function boxOf(d: api.Design, ids: readonly number[]): { min: number[]; max: number[] } {
  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];
  for (const id of ids) for (const f of api.facesOf(d, id) as api.Face[]) for (const t of f.tris) for (const v of t) for (let a = 0; a < 3; a++) {
    min[a] = Math.min(min[a]!, v.pos[a]!);
    max[a] = Math.max(max[a]!, v.pos[a]!);
  }
  return { min, max };
}

/** The clip main hands a design's paste: the page's copy with the library's ref added, as main's clipPaste adds it. */
const withRef = (c: ClipData, ref = 'Props.SoH'): ClipData => ({ ...c, props: { ...c.props!, ref } });

/** The clip actions over a page's host, its cursor at `cursor`, holding `held`; what they said and selected kept. */
function onHost(host: DocumentHost, held: ClipData | null, o: { cursor?: api.Vec3; selected?: number[]; dirty?: boolean } = {}) {
  const said: { text: string; kind?: string; title?: string }[] = [];
  const selected: (readonly number[])[] = [];
  let clip = held;
  const d: ClipDeps = {
    host: () => ({ design: host.design, companion: host.companion, cursor: o.cursor ?? ([5, 8, 4] as api.Vec3), edit: host.edit.bind(host) }) as never,
    selected: () => o.selected ?? [],
    name: () => host.design.name ?? 'Untitled',
    copy: async (c) => {
      clip = clipFromPage(c);
      return clip !== null;
    },
    paste: async () => clip,
    hasClip: () => clip !== null,
    dirty: () => o.dirty ?? false,
    select: (ids) => void selected.push(ids),
    status: (text, kind, title) => void said.push({ text, ...(kind ? { kind } : {}), ...(title ? { title } : {}) }),
  };
  const r = new ActionRegistry({ status: (t) => void said.push({ text: t }), busy: () => false });
  registerClipActions(r, d);
  const run = async (id: 'object.copy' | 'object.paste' | 'object.pastePlain'): Promise<boolean> => {
    const ran = r.run(id, 'object');
    for (let i = 0; i < 5; i++) await settle();
    return ran;
  };
  return { r, said, selected, run, get held() { return clip; } };
}

it('what the core made for the other side of the ship is not picked with what was pasted', async () => {
  const { host } = await loopDoc().open(api.saveDesign(api.newDesign('spacecraft', 'Target')), null);
  const ring = [[12, 0], [16, 0], [16, 3], [12, 3]] as const;
  const section = (id: string, at: number): api.FormSection => ({ id, at, places: ring.map(([u, v]) => [u, at, v]), radii: ring.map(() => 0) });
  const form: api.FormShape = { axis: 'y', frame: api.identity(), corners: ['c1', 'c2', 'c3', 'c4'], half: false, sections: [section('s1', 0), section('s2', 20)], smooth: false, ends: 'both' };
  await host.edit('A form on both sides', [api.addForm(form, { bothSides: true })]);
  await settle();
  const before = host.design;
  expect(before.parts).toHaveLength(2);
  // A plate on the starboard one, 2 ft each way and 1 ft high. What reaches further from the skin doesn't stand on it by itself, and stays on its side.
  const from = api.applyEdits(api.newDesign('spacecraft', 'Ship'), [api.addPartOfType('Hull', { faces: api.box([20, 0, 0], [22, 2, 1]) })]).design;
  const s = onHost(host, clipFromPage(copyClip(from, api.EMPTY_COMPANION, [from.parts[0]!.id], 'Ship', false)), { cursor: [14, 10, 3.5] });
  expect(await s.run('object.paste')).toBe(true);
  const [own, far] = newIds(before, host.design);
  expect(boxOf(host.design, [own!]).min[0]).toBeCloseTo(13, 6);
  expect(boxOf(host.design, [far!]).max[0]).toBeCloseTo(-13, 6);
  expect(s.selected).toEqual([[own]]);
});

describe('copy and paste with the prop library', () => {
  it('copy of a whole prop in the library pastes linked in a design: placed prop recorded, ref from main', async () => {
    const lib = library();
    const ids = lib.members.Table!;
    expect(wholeProps(lib.companion, ids)).toEqual({ keys: [lib.keys.Table] });
    const clip = copyClip(lib.design, lib.companion, ids, 'Props', false);
    expect(clip.props).toMatchObject({ keys: [lib.keys.Table], dirty: false });
    expect(api.libraryOf(api.readCompanion(clip.props!.companion).companion)?.id).toBe('lib-test');
    expect(clip.plainWhy).toBeUndefined();
    const host = await roomsHost();
    const before = host.design;
    const cursor: api.Vec3 = [5, 8, 4];
    const s = onHost(host, withRef(clip), { cursor });
    expect(await s.run('object.paste')).toBe(true);
    expect(host.undoLabel).toBe(TEXT.clip.step(4));
    const added = newIds(before, host.design);
    expect(added).toHaveLength(4);
    expect(s.selected).toEqual([added]);
    // One placed prop of the table, from the library at the ref main gave.
    const placed = api.placedPropsOf(host.companion);
    expect(Object.values(placed.placed).map((p) => p.prop)).toEqual([lib.keys.Table]);
    expect(Object.values(placed.libraries).map((l) => [l.path, l.id])).toEqual([['Props.SoH', 'lib-test']]);
    for (const id of added) expect(api.placedOf(host.companion, id)).not.toBeNull();
    // The clip's center on the cursor, as Paste puts it; the room parts in the room under the cursor.
    const box = boxOf(host.design, added);
    for (let a = 0; a < 3; a++) expect((box.min[a]! + box.max[a]!) / 2).toBeCloseTo(cursor[a]!, 6);
    for (const id of added) if (typeOf(api.getPart(host.design, id)!) === 'Mesh') expect(api.getPart(host.design, id)!.header.group).toBe('Mess');
    for (const id of added) expect(api.staleNormalCorners(api.getPart(host.design, id)!.faces)).toBe(0);
    expect(s.said.at(-1)?.text.startsWith(TEXT.clip.pasted(4, 'Props').slice(0, -1))).toBe(true);
    // One undo takes it away whole.
    await host.undo();
    await settle();
    expect(host.design.parts).toHaveLength(before.parts.length);
    expect(Object.keys(api.placedPropsOf(host.companion).placed)).toEqual([]);
  });

  it('copy of part of a prop pastes plain, with the reason naming the prop', async () => {
    const lib = library();
    const ids = lib.members.Table!.slice(0, 2);
    expect(wholeProps(lib.companion, ids)).toEqual({ why: 'partial', prop: 'Table' });
    // A free part with a whole prop: no prop is cut, but the free part isn't in one.
    const free = lib.design.parts.find((p) => typeOf(p) === 'Room')!.id;
    expect(wholeProps(lib.companion, [...lib.members.Terminal!, free])).toEqual({ why: 'partial' });
    expect(wholeProps(api.EMPTY_COMPANION, ids)).toEqual({ why: 'none' });
    // Through the page's Copy and main's clipboard: no props, the reason kept for the paste.
    const libHost = (await loopDoc().open(lib.bytes, lib.text)).host;
    await settle();
    const from = onHost(libHost, null, { selected: ids });
    expect(await from.run('object.copy')).toBe(true);
    expect(from.held?.props).toBeUndefined();
    expect(from.held?.partial).toEqual({ prop: 'Table' });
    expect(from.held?.plainWhy).toBeUndefined();
    const host = await roomsHost();
    const before = host.design;
    const s = onHost(host, from.held);
    await s.run('object.paste');
    expect(newIds(before, host.design)).toHaveLength(2);
    expect(host.companion.props).toBeUndefined();
    expect(s.said.at(-1)?.text).toContain(TEXT.clip.notWholeProps('Table'));
    expect(TEXT.clip.notWholeProps(null)).not.toBe(TEXT.clip.notWholeProps('Table'));
    // A copy of parts in no prop at all says that, not that some of them are in none.
    const rooms = lib.design.parts.filter((p) => typeOf(p) === 'Room').map((p) => p.id);
    expect(wholeProps(lib.companion, rooms)).toEqual({ why: 'noProps' });
    const roomsClip = clipFromPage(copyClip(lib.design, lib.companion, rooms, 'Props', false))!;
    expect(roomsClip.partial).toEqual({ prop: null, noProps: true });
    expect(pasteEdit(roomsClip, [0, 0, 0], { design: before, companion: api.EMPTY_COMPANION }, false).note).toBe(TEXT.clip.noPropsCopied);
    expect(TEXT.clip.noPropsCopied).not.toBe(TEXT.clip.notWholeProps(null));
    // Main's own reason (a design with no folder) is the note when it sends one.
    const { props: _p, ...plain } = copyClip(lib.design, lib.companion, lib.members.Table!, 'Props', false);
    expect(pasteEdit({ ...plain, plainWhy: TEXT.props.plainNoFolder }, [0, 0, 0], { design: before, companion: api.EMPTY_COMPANION }, false).note).toBe(TEXT.props.plainNoFolder);
  });

  it('copy while the library tab is unsaved pastes linked with the unsaved note', async () => {
    const lib = library();
    const libHost = (await loopDoc().open(lib.bytes, lib.text)).host;
    await settle();
    const from = onHost(libHost, null, { selected: lib.members.Terminal!, dirty: true });
    await from.run('object.copy');
    expect(from.held?.props?.dirty).toBe(true);
    const host = await roomsHost();
    const s = onHost(host, withRef(from.held!));
    await s.run('object.paste');
    expect(Object.values(api.placedPropsOf(host.companion).placed).map((p) => p.prop)).toEqual([lib.keys.Terminal]);
    expect(s.said.at(-1)?.text).toContain(TEXT.clip.libraryUnsaved);
    // Saved, no such note.
    const saved = onHost(await roomsHost(), withRef(copyClip(lib.design, lib.companion, lib.members.Terminal!, 'Props', false)));
    await saved.run('object.paste');
    expect(saved.said.at(-1)?.text).not.toContain(TEXT.clip.libraryUnsaved);
  });

  it('paste into the library itself is plain, with its note', async () => {
    const lib = library();
    const libHost = (await loopDoc().open(lib.bytes, lib.text)).host;
    await settle();
    const before = libHost.design;
    const s = onHost(libHost, withRef(copyClip(lib.design, lib.companion, lib.members.Table!, 'Props', false)));
    expect(await s.run('object.paste')).toBe(true);
    expect(newIds(before, libHost.design)).toHaveLength(4);
    expect(libHost.companion.props).toBeUndefined();
    expect(libHost.undoLabel).toBe(TEXT.clip.step(4));
    expect(s.said.at(-1)?.text).toContain(TEXT.clip.plainInLibrary);
  });

  it("a linked paste fills an unfound door side as core's placedRooms does: the library's group, the same parts as place_prop's", () => {
    const lib = library();
    const clip = withRef(copyClip(lib.design, lib.companion, lib.members.Door!, 'Props', false));
    // Mess and Galley in a hull; the door pasted into Mess's outer wall at x = 0, so one side is Outside.
    const here = api.applyEdits(api.newDesign('spacecraft', 'Target'), [
      api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Mess' }),
      api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Galley' }),
      api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-1, -1, -1], [43, 17, 13])) }),
    ]).design;
    const c = api.clipCenter(api.loadDesign(clip.bytes));
    const cursor: api.Vec3 = [c[0] - 20.75, c[1] - 20, c[2]];
    const made = pasteEdit(clip, cursor, { design: here, companion: api.EMPTY_COMPANION }, false);
    // The placement core would make from placedRooms' answer, at the same matrix.
    const input: api.LibraryInput = { design: api.loadDesign(clip.bytes), companion: api.readCompanion(clip.props!.companion).companion, path: 'Props.SoH' };
    const key = clip.props!.keys[0]!;
    const matrix = api.multiply(api.translation([cursor[0] - c[0], cursor[1] - c[1], cursor[2] - c[2]]), api.libraryOf(input.companion)!.props[key]!.frame);
    const rooms = api.placedRooms(here, input, key, matrix);
    expect(rooms.unfound).toHaveLength(1);
    const a = new api.DesignDocument(here as never);
    const b = new api.DesignDocument(here as never);
    const notes = (e: api.ChangeEvent): readonly string[] => ('notes' in e ? e.notes ?? [] : []);
    const pasted = a.apply(api.commandOf(made.edit) as never) as api.ChangeEvent;
    const placed = b.apply(api.commandOf(api.placeProps(input, [{ prop: key, matrix, roomGroup: rooms.room, backGroup: rooms.back }], true)) as never) as api.ChangeEvent;
    expect(Buffer.from(a.save()).equals(Buffer.from(b.save()))).toBe(true);
    expect(notes(pasted)).toEqual(notes(placed));
    expect(a.companion.props).toEqual(b.companion.props);
    // This door prop holds no room part on its unfound side, so nothing kept the library's group and no note says so.
    expect(rooms.unfound).toEqual(['back']);
    expect(notes(pasted).filter((n) => n.startsWith('No room was'))).toEqual([]);
  });

  it("a linked paste with its middle dead center in a doorway takes the door's stored front, from the design's companion", () => {
    const lib = library();
    const clip = withRef(copyClip(lib.design, lib.companion, lib.members.Terminal!, 'Props', false));
    const doc = new api.DesignDocument(api.applyEdits(api.newDesign('spacecraft', 'Target'), [
      api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Mess' }),
      api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Galley' }),
    ]).design as never);
    const [mess, galley] = (doc.design as unknown as api.Design).parts.filter((p) => typeOf(p) === 'Room').map((p) => p.id);
    doc.apply(api.commandOf(api.addDoorBetween(mess!, galley!, { center: [20.75, 8, 4] })) as never);
    const parts = (): readonly api.Part[] => (doc.design as unknown as api.Design).parts;
    const door = parts().find((p) => typeOf(p) === 'Door')!.id;
    const doorway = parts().find((p) => typeOf(p) === 'RoomVoid' && api.readSettings(p).assoc_part === door)!.id;
    /** The group of the terminal pasted linked with its middle on the leaf's middle. */
    const pastedGroup = (): string | null => {
      const here = { design: doc.design as unknown as api.Design, companion: doc.companion as unknown as api.Companion };
      const made = pasteEdit(clip, [20.75, 8, 4], here, false);
      const out = new api.DesignDocument(here.design as never, { companion: here.companion } as never);
      const e = out.apply(api.commandOf(made.edit) as never) as { added?: number[] };
      return (out.design as unknown as api.Design).parts.find((p) => p.id === e.added!.at(-1))!.header.group;
    };
    expect(pastedGroup()).toBe('Galley');
    // Turned half round about the leaf's middle: the faces read the same, the stored front faces Mess.
    const turn = api.multiply(api.translation([20.75, 8, 0]), api.multiply(api.rotation([0, 0, 1], 180), api.translation([-20.75, -8, 0])));
    doc.apply(api.commandOf(api.transformParts([door, doorway], turn)) as never);
    expect(pastedGroup()).toBe('Mess');
  });

  it("a linked paste core can't find a prop's rooms for is refused in core's words, and changes nothing", async () => {
    const lib = library();
    const host = await roomsHost();
    const before = host.design;
    // The clip's props name a key its library lacks: placedRooms refuses it first, in its words.
    const clip = withRef(copyClip(lib.design, lib.companion, lib.members.Door!, 'Props', false));
    const bad: ClipData = { ...clip, props: { ...clip.props!, keys: ['prop-99'] } };
    let why = '';
    try {
      api.placedRooms(before, { design: lib.design, companion: lib.companion, path: 'Props.SoH' }, 'prop-99', api.identity());
    } catch (err) {
      why = (err as Error).message;
    }
    expect(why).toMatch(/prop's rooms/);
    expect(() => pasteEdit(bad, [5, 8, 4], { design: before, companion: api.EMPTY_COMPANION }, false)).toThrow(why);
    const s = onHost(host, bad);
    await s.run('object.paste');
    expect(host.design).toBe(before);
    expect(s.said.at(-1)?.kind).toBe('problem');
    expect(s.said.at(-1)?.text).toMatch(/prop's rooms/);
  });

  it('Paste as Plain Copy of a library clip makes no props key', async () => {
    const lib = library();
    const host = await roomsHost();
    const before = host.design;
    const clip = withRef(copyClip(lib.design, lib.companion, lib.members.Table!, 'Props', false));
    const s = onHost(host, clip);
    expect(await s.run('object.pastePlain')).toBe(true);
    const added = newIds(before, host.design);
    expect(added).toHaveLength(4);
    expect(host.companion.props).toBeUndefined();
    expect(host.undoLabel).toBe(TEXT.clip.step(4));
    expect(s.selected).toEqual([added]);
    expect(s.said.at(-1)?.text).toBe(TEXT.clip.pasted(4, 'Props'));
    // pasteEdit says the same: plain is pasteParts, with no note.
    const e = pasteEdit(clip, [0, 0, 0], { design: before, companion: api.EMPTY_COMPANION }, true);
    expect(e.edit.op).toBe('pasteParts');
    expect(e.note).toBeNull();
  });

  it('a clip from an ordinary design pastes plain as before, byte for byte', async () => {
    const src = ship();
    const clip = copyClip(src, api.EMPTY_COMPANION, [3, 4], 'Ship', false);
    expect(clip.props).toBeUndefined();
    expect(clip.partial).toBeUndefined();
    const other = ship('Other');
    const cursor: api.Vec3 = [30, 40, 50];
    const loaded = api.loadDesign(clip.bytes);
    const c = api.clipCenter(loaded);
    const want = api.applyEdits(other, [api.pasteParts(loaded, api.translation([cursor[0] - c[0], cursor[1] - c[1], cursor[2] - c[2]]))]).design;
    const got = pasteEdit(clip, cursor, { design: other, companion: api.EMPTY_COMPANION }, false);
    expect(got.note).toBeNull();
    expect(api.saveDesign(api.applyEdits(other, [got.edit]).design)).toEqual(api.saveDesign(want));
  });

  it('Duplicate Linked on a placed prop with a painted top duplicates it linked with the painted top, and leaves companion.links unchanged', async () => {
    const lib = library();
    const host = await roomsHost();
    await host.edit('Place', [api.placeProps({ design: lib.design, companion: lib.companion, path: 'Props.SoH' }, [{ prop: lib.keys.Table!, matrix: api.translation([2, 2, 0]), roomGroup: 'Mess' }])]);
    await settle();
    const placed = Object.values(api.placedPropsOf(host.companion).placed)[0]!;
    const top = placed.parts.find((p) => p.from === Object.keys(api.libraryOf(lib.companion)!.props[lib.keys.Table!]!.members)[0])!.id;
    // The table top's upper face painted with slot 3: a paint override.
    const faces = api.facesOf(host.design, top) as api.Face[];
    const zTop = boxOf(host.design, [top]).max[2]!;
    const upper = faces.findIndex((f) => f.tris.every((t) => t.every((v) => Math.abs(v.pos[2] - zTop) < 1e-9)));
    await host.edit('Paint', [api.setFaceAttributes(top, [upper], { texIndex: 3 })]);
    await settle();
    expect(api.propOverrides(host.design, host.companion).get(top)).toEqual({ shape: false, paint: true });
    const links = structuredClone(host.companion.links);
    // Only the top selected: the whole prop is copied, with a note saying so.
    const before = host.design;
    const { edits, note } = duplicateEdits(host.design, host.companion, [top], api.translation([0, 6, 0]), true);
    expect(edits.map((e) => e.op)).toEqual(['duplicatePlacedProps']);
    expect(note).toBe(TEXT.props.duplicatedWhole('Table'));
    await host.edit(TEXT.menu.duplicateLinkedStep, edits);
    await settle();
    const added = newIds(before, host.design);
    expect(added).toHaveLength(4);
    const all = Object.values(api.placedPropsOf(host.companion).placed);
    expect(all.map((p) => p.prop)).toEqual([lib.keys.Table, lib.keys.Table]);
    const copyTop = all[1]!.parts.find((p) => p.from === all[0]!.parts.find((q) => q.id === top)!.from)!.id;
    expect(added).toContain(copyTop);
    const painted = (api.facesOf(before, top) as api.Face[])[upper]!.attr;
    expect(painted).not.toEqual(faces[upper]!.attr);
    expect((api.facesOf(host.design, copyTop) as api.Face[])[upper]!.attr).toEqual(painted);
    expect(api.propOverrides(host.design, host.companion).get(copyTop)).toEqual({ shape: false, paint: true });
    expect(host.companion.links).toEqual(links);
    // Every part of it selected: no note. Placed parts mixed with others: refused with its reason.
    expect(duplicateEdits(host.design, host.companion, all[0]!.parts.map((p) => p.id), undefined, true).note).toBeNull();
    const room = host.design.parts.find((p) => typeOf(p) === 'Room')!.id;
    expect(() => duplicateEdits(host.design, host.companion, [top, room], undefined, true)).toThrow(TEXT.props.mixedDuplicate);
    // Shift+D stays plain: duplicatePart for each part.
    expect(duplicateEdits(host.design, host.companion, [top], undefined, false).edits.map((e) => e.op)).toEqual(['duplicatePart']);
  });

  it('Duplicate Linked on a placed door prop copies the door with its record and its helpers tied to the copy', async () => {
    const lib = library();
    const host = await roomsHost();
    await host.edit('Place', [api.placeProps({ design: lib.design, companion: lib.companion, path: 'Props.SoH' }, [{ prop: lib.keys.Door!, matrix: api.translation([0, -20, 0]), roomGroup: 'Galley', backGroup: 'Mess' }])]);
    await settle();
    const door = host.design.parts.find((p) => typeOf(p) === 'Door')!.id;
    const before = host.design;
    const { edits } = duplicateEdits(host.design, host.companion, [door], api.translation([0, 0, 20]), true);
    expect(edits.map((e) => e.op)).toEqual(['duplicatePlacedProps']);
    await host.edit(TEXT.menu.duplicateLinkedStep, edits);
    await settle();
    const added = newIds(before, host.design);
    const copy = added.find((id) => typeOf(api.getPart(host.design, id)!) === 'Door')!;
    expect(api.doorRecordOf(host.companion, copy)).not.toBeNull();
    // Each helper of the copy names the copy, never the first door.
    const helpers = added.filter((id) => id !== copy);
    expect(helpers.length).toBeGreaterThan(0);
    const ties = helpers.map((id) => api.readSettings(api.getPart(host.design, id)!).assoc_part).filter((t) => typeof t === 'number' && t > 0);
    expect(ties.length).toBeGreaterThan(0);
    for (const t of ties) expect(t).toBe(copy);
    expect(Object.values(api.placedPropsOf(host.companion).placed).map((p) => p.prop)).toEqual([lib.keys.Door, lib.keys.Door]);
  });

  it('object.pastePlain: menu, F3 and available agree with no clip and with one', async () => {
    const lib = library();
    const clip = withRef(copyClip(lib.design, lib.companion, lib.members.Table!, 'Props', false));
    const host = await roomsHost();
    const editMenu = (o: { clip: boolean; mode: 'object' | 'edit' | null }) =>
      menuTemplate({
        platform: 'win32', dev: false, command: () => undefined, keymap: KEYMAP, clip: o.clip,
        model: { mode: o.mode, parts: 0, picked: 0, linked: false, props: NO_PROPS },
      }).find((m) => m.label === TEXT.menu.edit)!.submenu as MenuItemConstructorOptions[];
    const item = (o: { clip: boolean; mode: 'object' | 'edit' | null }) => editMenu(o).find((i) => i.label === TEXT.menu.pastePlain)!;
    const f3 = (s: ReturnType<typeof onHost>) => searchEntries(s.r, KEYMAP, 'object').find((e) => e.id === 'object.pastePlain')?.available;
    // No clip.
    const none = onHost(host, null);
    expect(none.r.available('object.pastePlain', 'object')).toBe(TEXT.clip.empty);
    expect(f3(none)).toBe(TEXT.clip.empty);
    expect(item({ clip: false, mode: 'object' }).enabled).toBe(false);
    // On, with a clip: all three on; the menu item sends its action, after Paste, with its key.
    const on = onHost(host, clip);
    expect(on.r.available('object.pastePlain', 'object')).toBe(true);
    expect(f3(on)).toBe(true);
    const it = item({ clip: true, mode: 'object' });
    expect(it.enabled).toBe(true);
    expect(it).toMatchObject({ accelerator: 'CmdOrCtrl+Shift+V', registerAccelerator: false });
    const labels = editMenu({ clip: true, mode: 'object' }).map((i) => i.label);
    expect(labels.indexOf(TEXT.menu.pastePlain)).toBe(labels.indexOf(TEXT.menu.paste) + 1);
    // Edit mode has none.
    expect(on.r.available('object.pastePlain', 'edit')).toBeNull();
  });
});
