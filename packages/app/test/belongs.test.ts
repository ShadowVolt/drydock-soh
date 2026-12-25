// SPDX-License-Identifier: MIT
// Belongs to: what a panel can be tied to, the one-click mend of a panel with no station, and the words that lead there.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { remediesOf } from '../src/renderer/checks/mends';
import type { DocumentHost } from '../src/renderer/worker-host';
import { BelongsRow, tieEdit, tieOf } from '../src/renderer/view/belongs-row';
import { TEXT } from '../src/shared/text';
import { type FakeEl, installFakeDom } from './helpers/fake-dom';
import { loopDoc, settle } from './helpers/loop-host';

/** A design with these parts, in order; their ids follow. */
function ship(...names: string[]): { d: api.Design; ids: number[] } {
  let d = api.newDesign('spacecraft', 'Ties');
  const ids: number[] = [];
  names.forEach((name, i) => {
    d = api.applyEdit(d, api.addPartOfType(name, { at: [i * 6, 0, 2.4], facing: [0, 1, 0] })).design;
    ids.push(d.parts[d.parts.length - 1]!.id);
  });
  return { d, ids };
}

const row = (parts: number[]): Parameters<typeof remediesOf>[0] => ({ key: 'k', problem: { id: 'service-panel-unassociated', parts } }) as never;

describe('Belongs to', () => {
  it("a weapon panel's choices are the fire control stations, and the check ties it in one click only where there is one", () => {
    const { d, ids } = ship('PanelWeapon', 'StationFireControl', 'StationEngineer');
    const [panel, fire] = ids as [number, number];
    expect(tieOf(d, panel)).toMatchObject({ now: 0, fits: [fire] });
    expect(remediesOf(row([panel]), new Map(), d)).toEqual([{ by: 'tie', word: TEXT.launch.tie }]);
    const tied = api.applyEdit(d, tieEdit(d, panel, fire)).design;
    expect(tieOf(tied, panel)!.now).toBe(fire);
    const two = ship('PanelWeapon', 'StationFireControl', 'ConsoleFireControl');
    expect(remediesOf(row([two.ids[0]!]), new Map(), two.d)).toEqual([]);
  });

  it("an FTL panel is offered the engineer stations with a drive, where any has one", () => {
    const { d, ids } = ship('PanelFTLDrive', 'StationEngineer', 'StationEngineer');
    const [panel, idle, driving] = ids as [number, number, number];
    expect(tieOf(d, panel)!.fits).toEqual([idle, driving]);
    const drive = api.partModule(d, driving)!.fits[0]!.cid;
    expect(tieOf(api.applyEdit(d, api.setPartModule(driving, drive)).design, panel)!.fits).toEqual([driving]);
  });

  it('a barrier shows the row only while it is tied, and letting go takes the state too', () => {
    let d = api.applyEdit(api.newDesign('spacecraft', 'Ties'), api.addPartOfType('Barrier', { faces: api.box([0, 0, 0], [4, 1, 4]) })).design;
    const barrier = d.parts[0]!.id;
    expect(tieOf(d, barrier)).toBeNull();
    d = api.applyEdit(d, api.addPartOfType('Door', { faces: api.box([8, 0, 0], [12, 1, 7]) })).design;
    const door = d.parts[d.parts.length - 1]!.id;
    d = api.applyEdit(d, api.setPartSettings(barrier, { assoc_part: door, assoc_state: 1 })).design;
    expect(tieOf(d, barrier)).toMatchObject({ now: door, fits: [] });
    const let_go = api.applyEdit(d, tieEdit(d, barrier, 0)).design;
    expect(api.readSettings(api.getPart(let_go, barrier)!)).toMatchObject({ assoc_part: 0, assoc_state: 0 });
  });

  it('the row names the stations, and a choice in it ties the panel in one undo step', async () => {
    const dom = installFakeDom();
    try {
      const { d, ids } = ship('PanelWeapon', 'StationFireControl', 'ConsoleFireControl');
      const [panel, , console_] = ids as [number, number, number];
      const { host } = await loopDoc().open(api.saveDesign(d), null);
      const ctx = { session: { host: host as DocumentHost }, status: () => undefined, view: { clickOff: () => undefined } };
      const belongs = new BelongsRow(ctx as never);
      const root = belongs.element as unknown as FakeEl;
      belongs.show([panel]);
      expect(root.hidden).toBe(false);
      expect(root.querySelector('.belongs')!.children).toHaveLength(3); // Nothing and the two
      const select = root.querySelector('.belongs')!;
      select.value = String(console_);
      select.fire('change', {});
      await settle();
      expect(tieOf(host.design, panel)!.now).toBe(console_);
      expect(host.undoLabel).toBe(TEXT.belongs.tieStep);
      belongs.show([console_]);
      expect(root.hidden).toBe(true);
    } finally {
      dom.restore();
    }
  });
});
