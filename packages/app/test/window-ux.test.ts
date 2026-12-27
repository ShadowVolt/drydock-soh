// SPDX-License-Identifier: MIT
// Window & 3D canopy UX: dedicated Window button on the Layout shelf (Wall Window + Canopy Window), Hatch under Entrance,
// LinkTool canopy controls & windowFrom/windowNow, ThingCard Make Window button + Window card, ContentsPanel hiding, and
// right-click Make Window opacity consistency.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ContentsPanel } from '../src/renderer/interior/contents-panel';
import { cutterEdgesOf } from '../src/renderer/interior/canopy-marks';
import type { InteriorDeps } from '../src/renderer/interior/deps';
import { entranceBuilds } from '../src/renderer/interior/entrance-tool';
import { LinkTool, windowFrom, windowNow } from '../src/renderer/interior/link-tool';
import { LAYOUT_BUTTONS } from '../src/renderer/interior/shelf-layout';
import { ThingCard } from '../src/renderer/interior/things/thing-card';
import { ModelMenus } from '../src/renderer/view/context-menu';
import { partRows } from '../src/renderer/view/part-rows';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { furnishRig, type FurnishRig } from './helpers/furnish-rig';

// Loft's own panel needs a drawn view; here only that it is opened counts.
const openForm = vi.hoisted(() => vi.fn());
vi.mock('../src/renderer/model/form/form-pane', async (original) => ({ ...(await original<object>()), formTools: () => ({ open: openForm }) }));

let dom: ReturnType<typeof installFakeDom>;
let rig: FurnishRig | null = null;
const disposables: { dispose(): void }[] = [];

beforeEach(() => {
  dom = installFakeDom();
});
afterEach(() => {
  for (const x of disposables.splice(0)) x.dispose();
  rig?.end();
  rig = null;
  dom.restore();
});

async function openRig(edits?: readonly api.Edit[]) {
  rig = await furnishRig(edits);
  const selListeners: (() => void)[] = [];
  const jobListeners: (() => void)[] = [];
  let ids: number[] = [];
  let job = rig.ctx.jobs.interior.now;
  const editToggle = vi.fn();
  Object.assign(rig.view.viewport, { onAfterRender: () => () => undefined });
  Object.assign(rig.view.scene, { boxOf: () => null });
  Object.assign(rig.view.edit, { toggle: editToggle });
  Object.defineProperty(rig.ctx.selection, 'ids', {
    get: () => ids,
    set: (v: number[]) => {
      ids = [...v];
      for (const fn of [...selListeners]) fn();
    },
    configurable: true,
  });
  Object.assign(rig.ctx.selection, {
    onChange: (fn: () => void) => {
      selListeners.push(fn);
      return () => {
        const i = selListeners.indexOf(fn);
        if (i >= 0) selListeners.splice(i, 1);
      };
    },
  });
  Object.defineProperty(rig.ctx.jobs.interior, 'now', {
    get: () => job,
    set: (to) => {
      job = to;
      for (const fn of [...jobListeners]) fn();
    },
    configurable: true,
  });
  Object.assign(rig.ctx.jobs.interior, {
    onChange: (fn: () => void) => {
      jobListeners.push(fn);
      return () => {
        const i = jobListeners.indexOf(fn);
        if (i >= 0) jobListeners.splice(i, 1);
      };
    },
  });
  return { ...rig, editToggle, setJob: (to: 'layout' | 'furnish' | 'crew') => void (job = to, jobListeners.forEach((fn) => fn())) };
}

function addPart(r: FurnishRig, type: 'Mesh' | 'Hull' | 'Window', lo: api.Vec3, hi: api.Vec3, group?: string): Promise<number> {
  const before = new Set(partRows(r.host.design).map((p) => p.id));
  return r.host
    .edit('add part', [api.addPartOfType(type, { faces: api.box(lo, hi) }, {}, group ? { group } : {})])
    .then(async () => {
      await r.wait(2);
      return partRows(r.host.design).find((p) => !before.has(p.id))!.id;
    });
}

describe('Layout shelf Window button and Entrance Hatch', () => {
  it('promotes Window to its own top-level button right after Opening with Wall Window and Canopy Window', () => {
    const ids = LAYOUT_BUTTONS.map((b) => b.id);
    const openingIdx = ids.indexOf('opening');
    const windowIdx = ids.indexOf('window');
    expect(openingIdx).toBeGreaterThanOrEqual(0);
    expect(windowIdx).toBe(openingIdx + 1);

    const openingBtn = LAYOUT_BUTTONS[openingIdx]!;
    expect(openingBtn.kinds({} as InteriorDeps).map((k) => k.id)).not.toContain('window');

    const winBtn = LAYOUT_BUTTONS[windowIdx]!;
    expect(winBtn.word).toBe(TEXT.interior.shelf.buttons.window);
    expect(winBtn.tip).toBe(TEXT.interior.shelf.tips.window);

    const kinds = winBtn.kinds({} as InteriorDeps);
    expect(kinds.map((k) => ({ id: k.id, word: k.word, tip: k.tip }))).toEqual([
      { id: 'wall', word: TEXT.interior.shelf.kinds.window.wall, tip: TEXT.interior.shelf.kindTips.wallWindow },
      { id: 'canopy', word: TEXT.interior.shelf.kinds.window.canopy, tip: TEXT.interior.shelf.kindTips.canopyWindow },
    ]);

    const opened: string[] = [];
    const fakeState = {
      tool: null as string | null,
      toolWith: {},
      openTool: (t: string | null) => {
        fakeState.tool = t;
        if (t) opened.push(t);
      },
    };
    const fakeDeps = { state: fakeState, ctx: { view: { edit: { on: false, toggle: () => undefined } } } } as unknown as InteriorDeps;

    kinds[1]!.run(fakeDeps);
    expect(windowNow()).toBe('picked');
    expect(opened.at(-1)).toBe('window');
    expect(kinds[1]!.on?.(fakeDeps)).toBe(true);
    expect(kinds[0]!.on?.(fakeDeps)).toBe(false);

    kinds[0]!.run(fakeDeps);
    expect(windowNow()).toBe('wall');
    expect(kinds[0]!.on?.(fakeDeps)).toBe(true);
    expect(kinds[1]!.on?.(fakeDeps)).toBe(false);
  });

  it('adds Hatch right after Ladder under Entrance', () => {
    const wayInBtn = LAYOUT_BUTTONS.find((b) => b.id === 'wayIn')!;
    const kinds = wayInBtn.kinds({} as InteriorDeps);
    const ladderIdx = kinds.findIndex((k) => k.id === 'ladder');
    const hatchIdx = kinds.findIndex((k) => k.id === 'hatch');
    expect(ladderIdx).toBeGreaterThanOrEqual(0);
    expect(hatchIdx).toBe(ladderIdx + 1);
    expect(kinds[hatchIdx]!.word).toBe(TEXT.interior.shelf.kinds.wayIn.hatch);
    expect(kinds[hatchIdx]!.tip).toBe(TEXT.interior.shelf.kindTips.hatch);

    const fakeState = { tool: null as string | null, toolWith: {}, openTool: (t: string | null) => void (fakeState.tool = t) };
    const fakeDeps = { state: fakeState, ctx: { view: { edit: { on: false, toggle: () => undefined } } } } as unknown as InteriorDeps;
    kinds[hatchIdx]!.run(fakeDeps);
    expect(fakeState.tool).toBe('markEntrance');
    expect(entranceBuilds() as string | null).toBe('none');
    expect(kinds[hatchIdx]!.on?.(fakeDeps)).toBe(true);
  });
});

describe('LinkTool canopy window mode and controls', () => {
  it('opens directly into wall or canopy mode via windowFrom/windowNow and shows canopy controls only in picked mode', async () => {
    const r = await openRig();
    const portRoom = r.room('Port cabin');
    r.state.pickRooms([portRoom]);

    windowFrom('picked');
    const canopyTool = new LinkTool(r.d, 'window');
    disposables.push(canopyTool);
    expect(windowNow()).toBe('picked');

    const panel = canopyTool.panel as unknown as FakeEl;
    const opacityInput = panel.querySelector('[data-field="canopyOpacity"]')!;
    expect(opacityInput).not.toBeNull();
    expect(opacityInput.value).toBe('25');
    expect(opacityInput.closest('.prop')!.hidden).toBe(false);

    const checkboxes = panel.querySelectorAll('input').filter((i) => i.type === 'checkbox');
    expect(checkboxes.length).toBe(2);
    expect(checkboxes[0]!.checked).toBe(true); // Cut hull
    expect(checkboxes[1]!.checked).toBe(false); // Keep original

    const roomSelect = panel.querySelector('select')!;
    expect(roomSelect.value).toBe(portRoom);
    expect(roomSelect.options[0]!.textContent).toBe(TEXT.interior.links.canopyRoomNone);

    // Switching to wall mode hides canopy controls.
    windowFrom('wall');
    const wallTool = new LinkTool(r.d, 'window');
    disposables.push(wallTool);
    expect(windowNow()).toBe('wall');
    const wallPanel = wallTool.panel as unknown as FakeEl;
    expect(wallPanel.querySelector('[data-field="canopyOpacity"]')!.closest('.prop')!.hidden).toBe(true);
  });

  it('passes opacity, cutHull, keepSource, and room into makeWindowFromPart', async () => {
    const r = await openRig();
    const stbdRoom = r.room('Starboard cabin');
    const meshId = await addPart(r, 'Mesh', [5, -1, 2], [9, 1, 6]);
    r.ctx.selection.ids = [meshId];

    windowFrom('picked');
    const tool = new LinkTool(r.d, 'window');
    disposables.push(tool);
    const panel = tool.panel as unknown as FakeEl;

    const opacityInput = panel.querySelector('[data-field="canopyOpacity"]')!;
    opacityInput.value = '40';
    opacityInput.fire('change');

    const checkboxes = panel.querySelectorAll('input').filter((i) => i.type === 'checkbox');
    // Uncheck Cut hull, check Keep original
    checkboxes[0]!.checked = false;
    checkboxes[0]!.fire('change');
    checkboxes[1]!.checked = true;
    checkboxes[1]!.fire('change');

    const roomSelect = panel.querySelector('select')!;
    roomSelect.value = stbdRoom;
    roomSelect.fire('change');

    const makeBtn = panel.querySelector('button.primary')!;
    expect(makeBtn.disabled).toBe(false);
    makeBtn.click();
    await r.wait(4);

    // Original mesh kept because keepSource: true; new Window created with opacity 0.40 and Starboard cabin group.
    expect(api.getPart(r.host.design, meshId)?.type).toBe(api.PART_TYPES.Mesh);
    const windows = partRows(r.host.design).filter((p) => p.type === api.PART_TYPES.Window);
    expect(windows).toHaveLength(1);
    const winId = windows[0]!.id;
    expect(api.getPart(r.host.design, winId)?.header.group).toBe('Starboard cabin');
    expect(api.faceAttributes(api.facesOf(r.host.design, winId)[0]!).opacity).toBeCloseTo(0.4, 2);
  });

  it('lofts a new canopy with the opacity and room set in the panel, picks it and opens its form, in one undo step', async () => {
    const r = await openRig();
    const stbdRoom = r.room('Starboard cabin');
    const picked: number[][] = [];
    Object.assign(r.ctx.selection, { set: (ids: number[]) => void picked.push([...ids]) });
    openForm.mockClear();
    windowFrom('picked');
    const tool = new LinkTool(r.d, 'window');
    disposables.push(tool);
    const panel = tool.panel as unknown as FakeEl;
    const opacityInput = panel.querySelector('[data-field="canopyOpacity"]')!;
    opacityInput.value = '40';
    opacityInput.fire('change');
    const roomSelect = panel.querySelector('select')!;
    roomSelect.value = stbdRoom;
    roomSelect.fire('change');
    const before = partRows(r.host.design).length;

    panel.querySelectorAll('button').find((b) => b.textContent === TEXT.interior.links.loftCanopy)!.click();
    await r.wait(6);

    const windows = partRows(r.host.design).filter((p) => p.type === api.PART_TYPES.Window);
    expect(windows).toHaveLength(1);
    const id = windows[0]!.id;
    expect(api.getPart(r.host.design, id)?.header.group).toBe('Starboard cabin');
    expect(api.faceAttributes(api.facesOf(r.host.design, id)[0]!).opacity).toBeCloseTo(0.4, 2);
    expect(picked).toEqual([[id]]);
    expect(openForm).toHaveBeenCalledOnce();
    await r.host.undo();
    await r.wait(2);
    expect(partRows(r.host.design)).toHaveLength(before);
  });

  it('gives a new canopy its settings in a step of their own when another step came in between', async () => {
    const r = await openRig();
    windowFrom('picked');
    const tool = new LinkTool(r.d, 'window');
    disposables.push(tool);
    const panel = tool.panel as unknown as FakeEl;
    const opacityInput = panel.querySelector('[data-field="canopyOpacity"]')!;
    opacityInput.value = '40';
    opacityInput.fire('change');
    const roomSelect = panel.querySelector('select')!;
    roomSelect.value = r.room('Starboard cabin');
    roomSelect.fire('change');
    const { amend } = r.host;
    let answer: unknown;
    r.host.amend = async (...a: Parameters<typeof amend>) => {
      await r.host.edit('Meanwhile', [api.addPartOfType('Mesh', { faces: api.box([60, 0, 0], [62, 2, 2]) })]);
      return (answer = await amend.apply(r.host, a)) as Awaited<ReturnType<typeof amend>>;
    };
    panel.querySelectorAll('button').find((b) => b.textContent === TEXT.interior.links.loftCanopy)!.click();
    await r.wait(8);
    expect(answer).toBe('stale');
    const windows = partRows(r.host.design).filter((p) => p.type === api.PART_TYPES.Window);
    expect(windows).toHaveLength(1);
    expect(api.getPart(r.host.design, windows[0]!.id)?.header.group).toBe('Starboard cabin');
    expect(api.faceAttributes(api.facesOf(r.host.design, windows[0]!.id)[0]!).opacity).toBeCloseTo(0.4, 2);
  });
});

describe('ThingCard Make Window button, Window Card, and ContentsPanel hiding', () => {
  it('shows Make Window button on a selected Mesh/Hull, converts it, and renders the dedicated Window card in Layout and Furnish', async () => {
    const r = await openRig();
    const card = r.put(new ThingCard(r.d));
    disposables.push(card);
    const root = card.element as unknown as FakeEl;

    // Place a Mesh straddling the hull ceiling/side so it cuts the hull when turned into a canopy Window.
    const canopyBox = await addPart(r, 'Mesh', [-2, -2, 8], [2, 2, 14]);
    r.ctx.selection.ids = [canopyBox];
    await r.wait(2);

    const makeWinBtn = root.querySelector('[data-action="makeWindow"]')!;
    const windowCard = root.querySelector('.window-card')!;
    expect(makeWinBtn.hidden).toBe(false);
    expect(makeWinBtn.textContent).toBe(TEXT.interior.windowCard.makeWindow);
    expect(windowCard.hidden).toBe(true);

    // Click Make Window → converts to Window with opacity 0.25 and canopyCuts tracking.
    makeWinBtn.click();
    await r.wait(4);

    expect(api.getPart(r.host.design, canopyBox)?.type).toBe(api.PART_TYPES.Window);
    expect(api.faceAttributes(api.facesOf(r.host.design, canopyBox)[0]!).opacity).toBeCloseTo(0.25, 2);
    expect(Array.isArray(r.host.companion.rooms?.extra?.canopyCuts)).toBe(true);

    // Window card is now visible in Furnish AND Layout, and shows the live Cut hull checkbox.
    expect(makeWinBtn.hidden).toBe(true);
    expect(windowCard.hidden).toBe(false);
    const cutHullBox = root.querySelector('[data-field="windowCutHull"]')!;
    expect(cutHullBox).not.toBeNull();
    expect(cutHullBox.checked).toBe(true);
    expect(cutHullBox.closest('label')!.text()).toBe(TEXT.interior.windowCard.cutHull);
    expect(cutHullBox.closest('label')!.title).toBe(TEXT.interior.windowCard.cutHullTip);

    r.setJob('layout');
    expect(root.hidden).toBe(false);
    expect(windowCard.hidden).toBe(false);

    // Toggling Cut hull off commits setCanopyWindow({ cutHull: false }) and removes live hull cut.
    cutHullBox.checked = false;
    cutHullBox.fire('change');
    await r.wait(4);
    expect(r.host.undoLabel).toBe(TEXT.interior.windowCard.label.cutHull);
    const cutsOff = r.host.companion.rooms?.extra?.canopyCuts as readonly { window: number }[] | undefined;
    expect(cutsOff?.some((c) => c.window === canopyBox) ?? false).toBe(false);
    expect(cutHullBox.checked).toBe(false);

    // Toggling Cut hull back on commits setCanopyWindow({ cutHull: true }) and restores live hull cut.
    cutHullBox.checked = true;
    cutHullBox.fire('change');
    await r.wait(4);
    expect(r.host.undoLabel).toBe(TEXT.interior.windowCard.label.cutHull);
    const cutsOn = r.host.companion.rooms?.extra?.canopyCuts as readonly { window: number }[] | undefined;
    expect(cutsOn?.some((c) => c.window === canopyBox)).toBe(true);
    expect(cutHullBox.checked).toBe(true);

    // Edit Shape toggles edit mode.
    root.querySelector('[data-action="editWindowShape"]')!.click();
    expect(r.editToggle).toHaveBeenCalledTimes(1);

    // Opacity slider reads 25% and commits 60% via setCanopyWindow.
    const opacityInput = root.querySelector('[data-field="windowOpacity"]')!;
    expect(opacityInput.value).toBe('25');
    opacityInput.value = '60';
    opacityInput.fire('change');
    await r.wait(3);
    expect(r.host.undoLabel).toBe(TEXT.interior.windowCard.label.opacity);
    expect(api.faceAttributes(api.facesOf(r.host.design, canopyBox)[0]!).opacity).toBeCloseTo(0.6, 2);

    // Style dropdown switches between Flush cutout and Raised canopy via setCanopyWindow.
    const styleSelect = root.querySelector('[data-field="windowStyle"]')!;
    expect(styleSelect.parentElement!.hidden).toBe(false);
    expect(styleSelect.value).toBe('flush');
    styleSelect.value = 'canopy';
    styleSelect.fire('change');
    await r.wait(4);
    expect(r.host.undoLabel).toBe(TEXT.interior.windowCard.label.style);
    const cutsCanopy = r.host.companion.rooms?.extra?.canopyCuts as readonly { window: number; style?: string }[] | undefined;
    expect(cutsCanopy?.find((c) => c.window === canopyBox)?.style).toBe('canopy');

    // cutterEdgesOf returns the tracked window's cutter wireframe edges.
    expect(cutterEdgesOf(r.host.design, r.host.companion, canopyBox).length).toBeGreaterThan(0);

    // Room dropdown updates header.group to Port cabin via setCanopyWindow and preserves canopyCuts!
    const roomSelect = root.querySelector('[data-field="windowRoom"]')!;
    const portRoom = r.room('Port cabin');
    roomSelect.value = portRoom;
    roomSelect.fire('change');
    await r.wait(4);
    expect(api.getPart(r.host.design, canopyBox)?.header.group).toBe('Port cabin');
    const cutsAfter = r.host.companion.rooms?.extra?.canopyCuts as readonly { window: number }[] | undefined;
    expect(cutsAfter?.some((c) => c.window === canopyBox)).toBe(true);

    // Setting Room to None clears header.group.
    roomSelect.value = '';
    roomSelect.fire('change');
    await r.wait(4);
    expect(api.getPart(r.host.design, canopyBox)?.header.group).toBeNull();
  });

  it('shows Cut hull unchecked for a plain Window not in canopyCuts and hides ContentsPanel when only Windows are picked', async () => {
    const r = await openRig();
    const card = r.put(new ThingCard(r.d));
    const contents = r.put(new ContentsPanel(r.d));
    disposables.push(card, contents);

    const plainWin = await addPart(r, 'Window', [-1, -1, 3], [1, 1, 6], 'Corridor');
    const plainMesh = await addPart(r, 'Mesh', [-1, -1, 2], [1, 1, 3], 'Corridor');

    // Selecting only the Window hides ContentsPanel and shows Cut hull unchecked.
    r.ctx.selection.ids = [plainWin];
    await r.wait(2);
    expect((contents.element as unknown as FakeEl).hidden).toBe(true);
    expect((card.element as unknown as FakeEl).querySelector('.window-card')!.hidden).toBe(false);
    expect((card.element as unknown as FakeEl).querySelector('[data-field="windowCutHull"]')!.checked).toBe(false);

    // Selecting a Mesh shows ContentsPanel again.
    r.ctx.selection.ids = [plainMesh];
    await r.wait(2);
    expect((contents.element as unknown as FakeEl).hidden).toBe(false);
  });

  it('commits setCanopyWindow for live Cut hull toggle and Room dropdown on a Window part', async () => {
    const r = await openRig();
    const card = r.put(new ThingCard(r.d));
    disposables.push(card);
    const root = card.element as unknown as FakeEl;

    const winId = await addPart(r, 'Window', [-1, -1, 3], [1, 1, 6]);
    r.ctx.selection.ids = [winId];
    await r.wait(2);

    const cutHullBox = root.querySelector('[data-field="windowCutHull"]')!;
    const roomSelect = root.querySelector('[data-field="windowRoom"]')!;
    expect(cutHullBox.checked).toBe(false);
    expect(cutHullBox.closest('label')!.text()).toBe(TEXT.interior.windowCard.cutHull);
    expect(cutHullBox.closest('label')!.title).toBe(TEXT.interior.windowCard.cutHullTip);

    const sent: { label: string; edits: readonly api.Edit[] }[] = [];
    vi.spyOn(r.host, 'edit').mockImplementation(async (label, list) => {
      sent.push({ label, edits: typeof list === 'function' ? [] : [...list] });
      return { kind: 'design', notes: [], warnings: [] };
    });

    // Toggle Cut hull ON -> commits setCanopyWindow(winId, { cutHull: true })
    cutHullBox.checked = true;
    cutHullBox.fire('change');
    await r.wait(2);
    expect(sent.at(-1)).toEqual({
      label: TEXT.interior.windowCard.label.cutHull,
      edits: [api.setCanopyWindow(winId, { cutHull: true })],
    });

    // Simulate companion.rooms.extra.canopyCuts containing winId -> checkbox reflects checked state
    const roomsEntry = r.host.companion.rooms as unknown as { extra?: Record<string, unknown> };
    roomsEntry.extra = { ...(roomsEntry.extra ?? {}), canopyCuts: [{ window: winId }] };
    card.update(new Set(['design']));
    expect(cutHullBox.checked).toBe(true);

    // Toggle Cut hull OFF -> commits setCanopyWindow(winId, { cutHull: false })
    cutHullBox.checked = false;
    cutHullBox.fire('change');
    await r.wait(2);
    expect(sent.at(-1)).toEqual({
      label: TEXT.interior.windowCard.label.cutHull,
      edits: [api.setCanopyWindow(winId, { cutHull: false })],
    });

    // Room dropdown change -> commits setCanopyWindow(winId, { room: portRoom })
    const portRoom = r.room('Port cabin');
    roomSelect.value = portRoom;
    roomSelect.fire('change');
    await r.wait(2);
    expect(sent.at(-1)).toEqual({
      label: TEXT.interior.windowCard.label.room,
      edits: [api.setCanopyWindow(winId, { room: portRoom })],
    });
  });

  it('opens Loft when Edit Shape is clicked on a Loft Window', async () => {
    const r = await openRig();
    const shape: api.FormDrawing = {
      kind: 'form',
      axis: 'y',
      frame: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
      corners: ['c1', 'c2', 'c3', 'c4'],
      half: false,
      smooth: false,
      ends: 'both',
      holes: [],
      steps: [],
      sections: [
        { id: 's1', at: -2, radii: [0, 0, 0, 0], places: [[-2, -2, 8], [2, -2, 8], [2, -2, 14], [-2, -2, 14]] },
        { id: 's2', at: 2, radii: [0, 0, 0, 0], places: [[-2, 2, 8], [2, 2, 8], [2, 2, 14], [-2, 2, 14]] },
      ],
    };
    const before = new Set(partRows(r.host.design).map((p) => p.id));
    await r.host.edit('add loft window', [api.addForm(shape, { type: 'Window' })]);
    await r.wait(2);
    const loftWinId = partRows(r.host.design).find((p) => !before.has(p.id))!.id;

    const card = r.put(new ThingCard(r.d));
    disposables.push(card);
    const root = card.element as unknown as FakeEl;

    openForm.mockClear();
    r.editToggle.mockClear();
    r.ctx.selection.ids = [loftWinId];
    await r.wait(2);

    const editBtn = root.querySelector('[data-action="editWindowShape"]')!;
    expect(editBtn.title).toBe(TEXT.interior.windowCard.editLoftTip);
    editBtn.click();
    expect(openForm).toHaveBeenCalledTimes(1);
    expect(r.editToggle).not.toHaveBeenCalled();
  });
});

describe('right-click Make Window opacity consistency', () => {
  it('passes opacity: 0.25 when converting a selected Mesh via the context menu', async () => {
    const r = await openRig();
    const meshId = await addPart(r, 'Mesh', [-1, -1, 2], [1, 1, 5]);
    r.ctx.selection.ids = [meshId];
    const menus = new ModelMenus({
      element: r.view.element as never,
      edit: { on: false, selection: null } as never,
      host: () => r.host,
      selection: r.ctx.selection as never,
      status: r.ctx.status,
      menuPx: () => [10, 10],
      send: () => undefined,
      keymap: () => r.ctx.keymap(),
    });
    disposables.push(menus);
    menus.open([10, 10]);
    const item = (r.view.element as unknown as FakeEl).querySelector('.floating-menu')!.querySelectorAll('button').find((b) => b.dataset.id === 'object.makeWindow');
    expect(item).toBeDefined();
    item!.click();
    await r.wait(4);

    expect(api.getPart(r.host.design, meshId)?.type).toBe(api.PART_TYPES.Window);
    expect(api.faceAttributes(api.facesOf(r.host.design, meshId)[0]!).opacity).toBeCloseTo(0.25, 2);
  });
});
