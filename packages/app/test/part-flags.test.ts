// SPDX-License-Identifier: MIT
// Hide, show and lock in object mode (renderer/view/part-flags.ts), on the game's own part flags (core's
// setPartFlags): what H, Shift+H and Alt+H send, what can't be picked or snapped to, and what the view does after a
// change (ShownParts). Plan E1 Task 9.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { flagEdit, hideEdits, hiddenParts, lockedParts, ShownParts, showAllEdit, snapSkip, unpickable, type ShownView } from '../src/renderer/view/part-flags';
import { Selection } from '../src/renderer/view/picking';
import { linkedChoices, linkedSelection } from '../src/renderer/model/edit-menus';
import type { DocumentHost } from '../src/renderer/document';
import { TEXT } from '../src/shared/text';
import { ShipScene } from '../src/renderer/view/ship-scene';
// Test-only deep imports: a palette image over 2048 px, which setPaletteSlot refuses, put in as a file may hold it.
import { encodePng } from '../../../tools/test/png';
import { withSlots } from '../../../tools/test/designs';

/** Three unit boxes, parts 1, 2 and 3, along x. */
function threeParts(...more: api.Edit[]): api.Design {
  return api.applyEdits(api.newDesign('spacecraft', 'T'), [
    api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) }),
    api.addPartOfType('Mesh', { faces: api.box([2, 0, 0], [3, 1, 1]) }),
    api.addPartOfType('Mesh', { faces: api.box([4, 0, 0], [5, 1, 1]) }),
    ...more,
  ]).design;
}

describe('the flag edits', () => {
  it('hideEdits hides the selection or the rest; showAllEdit shows every hidden part and names them', () => {
    expect(hideEdits([2], [1, 2, 3], 'selected')).toEqual(api.setPartFlags([2], { hidden: true }));
    expect(hideEdits([2], [1, 2, 3], 'unselected')).toEqual(api.setPartFlags([1, 3], { hidden: true }));
    // Nothing to hide: no edit.
    expect(hideEdits([], [1, 2, 3], 'selected')).toBeNull();
    expect(hideEdits([1, 2, 3], [1, 2, 3], 'unselected')).toBeNull();
    const d = threeParts(api.setPartFlags([1, 3], { hidden: true }));
    expect(showAllEdit(d)).toEqual({ edit: api.setPartFlags([1, 3], { hidden: false }), shown: [1, 3] });
    expect(showAllEdit(threeParts())).toBeNull();
    // The edit shows them again and keeps the faces' bytes.
    const shown = api.applyEdit(d, showAllEdit(d)!.edit).design;
    expect(hiddenParts(shown)).toEqual(new Set());
    for (const id of [1, 3]) expect(api.getPart(shown, id)!.faces).toEqual(api.getPart(d, id)!.faces);
  });

  it("flagEdit is one part's eye or lock, with H's and Lock Selected's undo labels; nothing when already as asked", () => {
    const d = threeParts(api.setPartFlags([2], { locked: true }));
    expect(flagEdit(d, 1, 'hidden', true)).toEqual({ label: TEXT.menu.hideStep, edit: api.setPartFlags([1], { hidden: true }) });
    expect(flagEdit(d, 2, 'locked', false)).toEqual({ label: TEXT.menu.unlockStep, edit: api.setPartFlags([2], { locked: false }) });
    expect(flagEdit(d, 1, 'locked', true)?.label).toBe(TEXT.menu.lockStep);
    expect(flagEdit(d, 2, 'locked', true)).toBeNull();
    expect(flagEdit(d, 1, 'hidden', false)).toBeNull();
    expect(flagEdit(d, 99, 'hidden', true)).toBeNull();
  });
});

describe('what hidden, locked and local view reach', () => {
  it('unpickable joins hidden, locked and what local view leaves out', () => {
    const d = threeParts(api.setPartFlags([1], { hidden: true }), api.setPartFlags([2], { locked: true }));
    expect(hiddenParts(d)).toEqual(new Set([1]));
    expect(lockedParts(d)).toEqual(new Set([2]));
    expect(unpickable(d, null)).toEqual(new Set([1, 2]));
    // Local view on part 2 alone: 3 is outside it too.
    expect(unpickable(d, new Set([2]))).toEqual(new Set([1, 2, 3]));
    expect(unpickable(threeParts(), null)).toEqual(new Set());
  });

  it('snapSkip holds a part both hidden and locked, and not a part only locked', () => {
    // Parts 1 hidden and locked, 2 locked, 3 outside local view.
    const d = threeParts(api.setPartFlags([1], { hidden: true, locked: true }), api.setPartFlags([2], { locked: true }));
    expect(snapSkip(d, new Set([1, 2]))).toEqual(new Set([1, 3]));
  });

  it("Select Linked skips a hidden twin; hiding a door's void leaves the door selected and the checks unchanged", () => {
    // Two parts on one material, the twin hidden: the linked pick is the first alone.
    const twins = threeParts(api.setPartFlags([2], { hidden: true }));
    const choices = linkedChoices(twins, 1, unpickable(twins, null));
    expect(choices[0]!.parts).not.toContain(2);
    expect(linkedSelection(choices[0]!.parts, 1)).toEqual([...choices[0]!.parts.filter((p) => p !== 1), 1]);
    expect(linkedChoices(twins, 1)[0]!.parts).toContain(2);
    // A door between two rooms and its doorway void: hide the void, and the door stays in the selection.
    let d = api.newDesign('spacecraft', 'Two rooms');
    for (const e of [api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }), api.addRoom({ box: [[20, 0, 0], [40, 16, 12]] }, { name: 'Hold' }), api.addPartOfType('Hull', { faces: api.box([-1, -1, -1], [41, 17, 13]) })]) d = api.applyEdit(d, e).design;
    const room = (g: string): number => d.parts.find((p) => p.type === api.PART_TYPES.Room && p.header.group === g)!.id;
    const r = api.applyEdit(d, api.addDoorBetween(room('Bridge'), room('Hold'), { center: [20, 8, 4] }));
    const door = r.design.parts.find((p) => p.type === api.PART_TYPES.Door)!.id;
    const voids = r.change.kind === 'parts' ? r.change.added.filter((id) => api.getPart(r.design, id)!.type !== api.PART_TYPES.Door && api.partTypeName(api.getPart(r.design, id)!.type).endsWith('Void')) : [];
    expect(voids.length).toBeGreaterThan(0);
    const before = api.checkDesign(r.design).problems;
    const hidden = api.applyEdit(r.design, hideEdits(voids, [], 'selected')!).design;
    const sel = new Selection();
    sel.set([door, ...voids]);
    const off = unpickable(hidden, null);
    sel.retain((id) => !off.has(id));
    expect(sel.ids).toEqual([door]);
    // The checks see every part: the same problems, the compressed size's byte count aside (the flag byte packs anew).
    const same = (ps: readonly api.Problem[]) => ps.map((p) => (p.id === 'compressed-size' ? { id: p.id, parts: p.parts } : p));
    expect(same(api.checkDesign(hidden).problems)).toEqual(same(before));
  });
});

/** ShownParts over a design the test changes: the scene's setShown calls, the selection, the edits sent. */
function rig(d0: api.Design) {
  let design = d0;
  const sent: { label: string; edits: readonly api.Edit[] }[] = [];
  const said: string[] = [];
  const host = {
    get design() {
      return design;
    },
    edit: async (label: string, edits: readonly api.Edit[]) => {
      sent.push({ label, edits });
      const r = api.applyEdits(design, edits);
      design = r.design;
      shown.changed(design, r.change);
      return r.change;
    },
  } as unknown as DocumentHost;
  const offs: ReadonlySet<number>[] = [];
  const selection = new Selection();
  const framed: (readonly number[])[] = [];
  let moved = 0;
  const viewport = { orbit: { target: [1, 2, 3], distance: 40, yaw: 0.5, pitch: 0.2, ortho: false }, frameSelected: (ids: readonly number[]) => void framed.push([...ids]), invalidate: () => undefined } as ShownView['viewport'];
  const pane: ShownView = { scene: { load: () => undefined, setShown: (s) => void offs.push(new Set(s)) }, viewport, selection, onNamedView: false, cameraMoved: () => void moved++ };
  const shown = new ShownParts({ host: () => host, pane, status: (t) => void said.push(t) });
  shown.load(design);
  /** A step made by another (Claude, an undo): the host has the new design before the view hears of it. */
  const elsewhere = (...edits: api.Edit[]): void => {
    const r = api.applyEdits(design, edits);
    design = r.design;
    shown.changed(design, r.change);
  };
  return { shown, sent, said, offs, selection, viewport, framed, moved: () => moved, design: () => design, elsewhere };
}

describe('ShownParts', () => {
  it('H hides the selection as one step and the selection empties; Shift+H hides the rest; Alt+H shows them and adds them to the selection', async () => {
    const t = rig(threeParts());
    t.selection.set([1, 2]);
    t.shown.hide('selected');
    await Promise.resolve();
    expect(t.sent).toEqual([{ label: TEXT.menu.hideStep, edits: [api.setPartFlags([1, 2], { hidden: true })] }]);
    expect(t.selection.ids).toEqual([]);
    expect(t.offs.at(-1)).toEqual(new Set([1, 2]));
    t.selection.set([3]);
    t.shown.hide('unselected');
    await Promise.resolve();
    // Only 3 is shown, and it is selected: nothing is left to hide.
    expect(t.sent.length).toBe(1);
    expect(t.said.at(-1)).toBe(TEXT.flags.nothingToHide);
    await t.shown.showHidden();
    expect(t.sent.at(-1)).toEqual({ label: TEXT.menu.showStep, edits: [api.setPartFlags([1, 2], { hidden: false })] });
    // As Blender's Reveal: what was selected stays, and what it shows is added (the last shown active).
    expect(t.selection.ids).toEqual([3, 1, 2]);
    expect(t.offs.at(-1)).toEqual(new Set());
    t.selection.set([1]);
    t.shown.hide('unselected');
    await Promise.resolve();
    expect(t.sent.at(-1)!.edits).toEqual([api.setPartFlags([2, 3], { hidden: true })]);
    expect(t.selection.ids).toEqual([1]);
  });

  it('Lock Selected keeps the parts drawn and empties the selection; Unlock All unlocks every locked part', async () => {
    const t = rig(threeParts());
    t.selection.set([2]);
    t.shown.lock();
    await Promise.resolve();
    expect(t.sent.at(-1)).toEqual({ label: TEXT.menu.lockStep, edits: [api.setPartFlags([2], { locked: true })] });
    expect(t.selection.ids).toEqual([]);
    expect(t.offs.at(-1)).toEqual(new Set());
    expect(t.shown.unpickable()).toEqual(new Set([2]));
    expect(t.shown.snapSkip()).toEqual(new Set());
    t.shown.unlockAll();
    await Promise.resolve();
    expect(t.sent.at(-1)).toEqual({ label: TEXT.menu.unlockStep, edits: [api.setPartFlags([2], { locked: false })] });
    t.shown.unlockAll();
    expect(t.said.at(-1)).toBe(TEXT.flags.nothingLocked);
    // The Outliner's eye goes the same way as H.
    t.shown.setFlag(3, 'hidden', true);
    await Promise.resolve();
    expect(t.sent.at(-1)).toEqual({ label: TEXT.menu.hideStep, edits: [api.setPartFlags([3], { hidden: true })] });
  });

  it('a change from elsewhere (Claude, an undo) that hides a selected part drops it from the selection', () => {
    const t = rig(threeParts());
    t.selection.set([1, 3]);
    t.elsewhere(api.setPartFlags([3], { hidden: true }));
    expect(t.selection.ids).toEqual([1]);
    expect(t.offs.at(-1)).toEqual(new Set([3]));
  });
});

describe('a picked number that another part takes', () => {
  it('a hull deleted with a barrier made in its number leaves nothing picked', () => {
    const t = rig(api.applyEdits(api.newDesign('spacecraft', 'N'), [api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [4, 4, 4]) })]).design);
    t.shown.followGame({ shown: () => false, set: () => undefined, onChange: () => () => undefined });
    t.selection.set([1]);
    t.elsewhere(api.deletePart(1), api.addPartOfType('Barrier', { faces: api.box([0, 0, 0], [4, 0.1, 4]) }));
    expect(api.getPart(t.design(), 1)?.type).toBe(api.PART_TYPES.Barrier);
    expect(t.selection.ids).toEqual([]);
  });
});

describe('the view polish (Surface A Task 6)', () => {
  /** A full-amount paint in theme color 0, exterior primary. */
  const themed = { colorTheme: 0, paint: { spec: 1, a: 65535, r: 0, g: 0, b: 0, pad: 0 } } as never;
  /**
   * ShownParts over a real ShipScene (no textures), the notes it says kept. Each open document is a host of its own
   * (a tab's DocumentHost); `open` shows document `doc`, as a tab switch or an open brings its host in (view-pane.ts
   * sessionChanged, bindHost, shown.load).
   */
  function sceneRig(d0: api.Design) {
    const hosts = new Map<string, DocumentHost>();
    let host: DocumentHost | null = null;
    const said: string[] = [];
    const scene = new ShipScene({ texture: () => null, clear: () => undefined });
    const viewport = { orbit: { target: [0, 0, 0], distance: 40, yaw: 0, pitch: 0, ortho: false }, frameSelected: () => undefined, invalidate: () => undefined } as ShownView['viewport'];
    const shown = new ShownParts({ host: () => host!, pane: { scene, viewport, selection: new Selection(), onNamedView: false, cameraMoved: () => undefined }, status: (t) => void said.push(t) });
    const open = (d: api.Design, doc = 'A'): void => {
      let h = hosts.get(doc);
      if (!h) hosts.set(doc, (h = { design: d } as unknown as DocumentHost));
      host = h;
      shown.load(d);
    };
    void d0;
    return { shown, scene, said, open };
  }

  it('the themed-faces note shows once per design, not on a tab switch', () => {
    const d = threeParts(api.setFaceAttributes(1, [0], themed));
    const other = api.applyEdits(api.newDesign('spacecraft', 'Other'), [api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) })]).design;
    const t = sceneRig(d);
    t.open(d, 'A');
    expect(t.said.filter((s) => s === TEXT.view.themedFaces)).toHaveLength(1);
    // Away to another design's tab and back: the design is drawn afresh, and the note isn't said again.
    t.open(other, 'B');
    t.open(d, 'A');
    expect(t.said.filter((s) => s === TEXT.view.themedFaces)).toHaveLength(1);
    // Another document of the same name (a second Untitled, a copy of the design): its own note, once.
    t.open(d, 'C');
    t.open(d, 'A');
    t.open(d, 'C');
    expect(t.said.filter((s) => s === TEXT.view.themedFaces)).toHaveLength(2);
  });

  it('the themed-faces count leaves hidden parts out', () => {
    // Parts 1 and 2 themed (one face and two), part 2 hidden: the count is part 1's face only.
    const d = threeParts(api.setFaceAttributes(1, [0], themed), api.setFaceAttributes(2, [0, 1], themed), api.setPartFlags([2], { hidden: true }));
    const t = sceneRig(d);
    t.open(d);
    expect(t.scene.themedFaces()).toBe(1);
    // Only the hidden part themed: no note at all.
    const hiddenOnly = threeParts(api.setFaceAttributes(2, [0, 1], themed), api.setPartFlags([2], { hidden: true }));
    const u = sceneRig(hiddenOnly);
    u.open(hiddenOnly);
    expect(u.scene.themedFaces()).toBe(0);
    expect(u.said).not.toContain(TEXT.view.themedFaces);
  });

  it('an image over 2048 px gets one message', () => {
    const png = encodePng(3000, 4, new Uint8Array(3000 * 4 * 3).fill(120));
    // A file may hold one (the game scales it on open); setPaletteSlot refuses it, so it goes in through the header.
    const d = threeParts();
    const withBig = withSlots(d, (s, i) => (i === 4 ? { texLibId: 0, image: png, imageName: 'big' } : s));
    const ids = api.checkDesign(withBig).problems.map((p) => p.id).filter((id) => id.startsWith('image-over'));
    expect(ids).toHaveLength(1);
    expect(ids[0]).toBe('image-over-write-limit');
    // The one message says both what Drydock does and what the game does.
    const p = api.checkDesign(withBig).problems.find((x) => x.id === 'image-over-write-limit')!;
    expect(p.detail).toMatch(/scales it down to fit 2048 px/);
  });
});
