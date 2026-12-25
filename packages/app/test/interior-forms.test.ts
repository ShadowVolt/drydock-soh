// SPDX-License-Identifier: MIT
// A form of the Interior tab: Save Room with no project folder open.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { SaveRoomForm } from '../src/renderer/interior/saved-rooms';
import { TEXT } from '../src/shared/text';
import { installFakeDom, type FakeEl } from './helpers/fake-dom';
import { loopHost, settle } from './helpers/loop-host';

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => void (dom = installFakeDom()));
afterEach(() => dom.restore());

/** A ship with one room, 10 ft high on a floor at 0, and no hull over it. */
async function oneRoom() {
  const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
  await host.edit('room', [api.makeRoom({ starter: 'box', size: [12, 10, 10] }, { name: 'Cabin' })]);
  await settle();
  return host;
}
const all = (e: FakeEl): FakeEl[] => [e, ...e.children.flatMap(all)];

it('Save Room with no project folder says so in its own words and has the way to one', async () => {
  const host = await oneRoom();
  const said: string[] = [], ran: string[] = [];
  const [room] = Object.keys(host.companion.rooms!.rooms);
  const g = globalThis as unknown as { window?: { drydock?: unknown } };
  const was = g.window;
  g.window = { drydock: { sendRoom: async () => ({ ok: false, reason: 'noProject' }) } };
  try {
    let shut = false;
    const form = new SaveRoomForm({
      host: () => host,
      state: { rooms: [room], activeRoom: room, row: () => ({ name: 'Cabin' }) },
      ctx: { status: (t: string) => void said.push(t), view: { mode: 'object' }, actions: { run: (a: string) => void ran.push(a) } },
    } as never, () => void (shut = true));
    const press = (label: string): void => all(form.element as unknown as FakeEl).find((e) => e.textContent === label)!.fire('click');
    const line = all(form.element as unknown as FakeEl).find((e) => e.children.some((c) => c.textContent === TEXT.interior.saved.needsFolder))!;
    expect(line.hidden).toBe(true);
    press(TEXT.interior.saved.confirm);
    await settle();
    expect([said, line.hidden, shut]).toEqual([[TEXT.interior.saved.needsFolder], false, false]);
    press(TEXT.props.openFolderButton);
    expect(ran).toEqual(['file.openFolder']);
  } finally {
    g.window = was;
  }
});
