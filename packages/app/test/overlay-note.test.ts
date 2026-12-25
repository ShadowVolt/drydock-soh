// SPDX-License-Identifier: MIT
// The overlay note (Surface B Task 5): after a hull edit carried along a part nobody marked as an overlay, the view
// names it with Mark as overlay and Never follow, one setOverlay each (core's ChangeEvent.overlays, R23).
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { OverlayNote } from '../src/renderer/surface/overlay-note';
import { followedParts, overlayNoteRow } from '../src/renderer/view/view-notes';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { opOf, steppedHost } from './helpers/uv-menus';

const GAP = 0.03;

/** A flat hull slab 4 by 4 ft (top at z = 0) and an unmarked Mesh plate lying GAP over its middle. */
function slabAndPlate(): { d: api.Design; hull: number; plate: number } {
  let d = api.newDesign('spacecraft', 'Overlay note');
  d = api.applyEdit(d, api.addPartOfType('Hull', { faces: api.box([0, 0, -1], [4, 4, 0]) })).design;
  const hull = d.parts.at(-1)!.id;
  const vs: [number, number, number][] = [[1.1, 1.1, GAP], [2.9, 1.1, GAP], [2.9, 2.9, GAP], [1.1, 2.9, GAP]];
  d = api.applyEdit(d, api.addPartOfType('Mesh', { faces: api.mesh(vs, [[0, 1, 2, 3]]) })).design;
  return { d, hull, plate: d.parts.at(-1)!.id };
}

function rig() {
  const s = slabAndPlate();
  const host = steppedHost(s.d);
  const parent = new FakeEl('div');
  const said: string[] = [];
  const note = new OverlayNote({ host: () => host, parent: parent as never, name: (id) => `Plate #${id}`, status: (t) => void said.push(t) });
  return { ...s, host, parent, note, said };
}

describe('the overlay note', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it('an unmarked part is named with two buttons after it followed', async () => {
    const r = rig();
    // A hull move carries the plate along: core names it in the change, and the note shows it.
    const change = await r.host.edit('Move', [api.transformParts([r.hull], api.translation([0, 0, 0.2]))]);
    expect(followedParts(change as never)).toEqual([r.plate]);
    r.note.changed(change);
    expect(r.note.parts).toEqual([r.plate]);
    const row = r.parent.querySelector(`[data-part="${r.plate}"]`)!;
    expect(row.text()).toContain(TEXT.surface.uv.overlay.followed(`Plate #${r.plate}`));
    expect(row.text()).toContain(`Plate #${r.plate}`);
    expect(row.querySelectorAll('button').map((b) => [b.dataset.mode, b.textContent])).toEqual([['follow', TEXT.surface.uv.overlay.mark], ['never', TEXT.surface.uv.overlay.never]]);
    expect(overlayNoteRow('X').buttons.map((b) => b.mode)).toEqual(['follow', 'never']);
    // A design edit that carries nothing puts it away; a companion step leaves it, and so does a save's own change in
    // place (the hull volume it stores comes as a 'design' change).
    r.note.changed({ kind: 'companion', keys: ['surface'] } as never);
    expect(r.note.parts).toEqual([r.plate]);
    r.note.changed({ kind: 'design', added: [], removed: [], changed: [] }, true);
    expect(r.note.parts).toEqual([r.plate]);
    r.note.changed({ kind: 'parts', added: [], removed: [], changed: [r.hull] });
    expect(r.note.element).toBeNull();
    // A change naming no part, or a part gone since, shows nothing.
    r.note.changed({ kind: 'parts', added: [], removed: [], changed: [], overlays: { followed: [999], unattached: [] } } as never);
    expect(r.note.element).toBeNull();
  });

  it('Never follow sends setOverlay never', async () => {
    const r = rig();
    r.note.changed(await r.host.edit('Move', [api.transformParts([r.hull], api.translation([0, 0, 0.2]))]));
    r.parent.querySelector('[data-mode="never"]')!.click();
    await new Promise((res) => setTimeout(res, 0));
    expect(r.host.sent).toHaveLength(2);
    expect(r.host.sent[1]!.label).toBe(TEXT.surface.uv.overlay.steps.never(`Plate #${r.plate}`));
    expect(r.host.sent[1]!.edits.map(opOf)).toEqual([{ op: 'setOverlay', args: [r.plate, 'never'] }]);
    expect(r.note.element).toBeNull();
    // Marked never: the next hull move leaves it where it is and names nothing.
    const was = api.facesOf(r.host.design, r.plate)[0]!.tris[0]![0]!.pos;
    const change = await r.host.edit('Move', [api.transformParts([r.hull], api.translation([0, 0, 0.2]))]);
    expect(followedParts(change as never)).toEqual([]);
    expect(api.facesOf(r.host.design, r.plate)[0]!.tris[0]![0]!.pos).toEqual(was);
  });

  it('Mark as overlay sends setOverlay follow', async () => {
    const r = rig();
    r.note.changed(await r.host.edit('Move', [api.transformParts([r.hull], api.translation([0, 0, 0.2]))]));
    expect(await r.note.mark(r.plate, 'follow')).toBe(true);
    expect(r.host.sent).toHaveLength(2);
    expect(r.host.sent[1]!.label).toBe(TEXT.surface.uv.overlay.steps.mark(`Plate #${r.plate}`));
    expect(r.host.sent[1]!.edits.map(opOf)).toEqual([{ op: 'setOverlay', args: [r.plate, 'follow'] }]);
    // Marked: it follows the next move without being named again.
    const change = await r.host.edit('Move', [api.transformParts([r.hull], api.translation([0, 0, 0.2]))]);
    expect(followedParts(change as never)).toEqual([]);
    expect(api.facesOf(r.host.design, r.plate)[0]!.tris[0]![0]!.pos[2]).toBeCloseTo(0.4 + GAP, 6);
  });
});
