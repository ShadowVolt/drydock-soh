// SPDX-License-Identifier: MIT
// What a room's panel says of floor and ceiling is what the core made (shared/interior-protocol.ts nowOf).
import { expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { nowOf } from '../src/shared/interior-protocol';

it('a room says whether floor and ceiling have pictures of their own', () => {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Look') as never);
  const says = (): boolean[] => Object.values(doc.companion.rooms!.rooms).map((r) => nowOf(r).ownPictures);
  const make = (name: string, ownPictures: boolean, x: number): void => {
    const frame = [1, 0, 0, x, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4;
    doc.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [10, 10, 10], frame }, { name, ownPictures })));
  };
  make('Cabin', true, 0);
  make('Hold', false, 40);
  expect(says()).toEqual([true, false]);
  const [cabin] = Object.keys(doc.companion.rooms!.rooms);
  doc.apply(api.commandOf(api.setRoom(cabin!, { ownPictures: false })));
  expect(says()).toEqual([false, false]);
});

it('a room in one flat color says so, and its own pictures take that off', () => {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Flat') as never);
  const now = () => nowOf(Object.values(doc.companion.rooms!.rooms)[0]!);
  doc.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [10, 10, 10] }, { name: 'Cabin', flatColor: true })));
  expect(now()).toMatchObject({ flatColor: true, ownPictures: false });
  doc.apply(api.commandOf(api.setRoom(Object.keys(doc.companion.rooms!.rooms)[0]!, { ownPictures: true })));
  expect(now()).toMatchObject({ flatColor: false, ownPictures: true });
});
