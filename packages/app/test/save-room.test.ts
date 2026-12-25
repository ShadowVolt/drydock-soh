// SPDX-License-Identifier: MIT
// Save Room from a ship (interior/saved-rooms.ts): the room reaches the library's document in its worker, over ports that
// clone each message as the app's do, and the library's page answers what became of it. What main tells the ship's tab
// of that is in prop-library-main.test.ts.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { op } from '@drydock-soh/core-rs';
import { receiveRooms } from '../src/renderer/interior/saved-rooms';
import type { TakenRoom } from '../src/shared/ipc';
import { TEXT } from '../src/shared/text';
import { loopDoc, settle } from './helpers/loop-host';

/** What a ship with one room, Cabin, sends. */
function sentCabin(): TakenRoom {
  const ship = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
  ship.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [12, 10, 9] }, { name: 'Cabin' })));
  const { text } = op('inside.text', { on: { design: ship.design, companion: ship.companion } as never, cursor: [0, 0, 0], layers: [] });
  return { design: api.saveDesign(ship.design), companion: text, rooms: Object.keys(ship.companion.rooms!.rooms), name: 'Cabin', shared: [], sent: 7 };
}

/** The room taken by the page of a design at Props.SoH with this companion. */
async function takenBy(companion: api.Companion) {
  const { host } = await loopDoc().open(api.saveDesign(api.newDesign('spacecraft', 'Props')), api.writeCompanion(companion));
  const held = [sentCabin()], told: unknown[] = [], said: string[] = [];
  receiveRooms(
    { takeSentRoom: async () => held.shift() ?? null, roomTaken: (sent, why) => void told.push([sent, why]), onRoomSent: () => () => undefined },
    { host, path: 'C:\\ships\\Props.SoH', onState: () => () => undefined },
    (text) => void said.push(text),
  );
  for (let i = 0; i < 20 && !told.length; i++) await settle();
  return { host, told, said };
}

describe('a room a ship sent', () => {
  it('is in the library as one undo step, through the worker', async () => {
    const { host, told, said } = await takenBy({ ...api.EMPTY_COMPANION, library: { id: 'lib-test', next: 1, props: {} } } as api.Companion);
    expect(told).toEqual([[7, null]]);
    expect(said[0]).toContain(TEXT.interior.saved.inLibrary('Cabin'));
    const names = (): string[] => Object.values(api.libraryOf(host.companion)!.props).map((p) => p.name);
    expect(names()).toEqual(['Cabin']);
    expect(Object.values(host.companion.rooms!.rooms).map((r) => r.name)).toEqual(['Cabin']);
    await host.undo();
    await settle();
    expect(names()).toEqual([]);
    expect(host.undoLabel).toBeNull();
  });

  it('is refused by a Props.SoH that is no library, and the answer says why', async () => {
    const { told, said } = await takenBy(api.EMPTY_COMPANION);
    expect(told).toEqual([[7, said[0]]]);
    expect(said[0]).toMatch(/isn't one/);
  });
});
