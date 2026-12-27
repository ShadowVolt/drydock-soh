// SPDX-License-Identifier: MIT
// The players a ship is for (renderer/interior/players.ts, column/player-size.ts), and how they are kept with it.
import { expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { bodyOf, sizesFor } from '../src/renderer/interior/column/player-size';
import { FittedSizes, HUMAN_EYE_FT, largestSize, playerSize } from '../src/renderer/interior/players';

const on = (players?: { eyeFt: number; largestEyeFt?: number }) => ({ host: () => ({ companion: { rooms: players ? { players } : {} } }) });

it('is a human where the ship says nothing', () => {
  expect([playerSize(on()), largestSize(on())]).toEqual([1, 1]);
  expect(sizesFor(HUMAN_EYE_FT, null)).toEqual({});
  expect(sizesFor(2, 1)).toEqual({ eyeFt: 2 });
  expect(sizesFor(HUMAN_EYE_FT, 7)).toEqual({ largestEyeFt: 7 });
});
it('fits what a tool begins with, and gives a human their sizes back', () => {
  const size = { width: 6, height: 10 };
  const f = new FittedSizes(size, ['width'], ['height']);
  f.fit(on({ eyeFt: HUMAN_EYE_FT / 2 }));
  expect(size).toEqual({ width: 3, height: 5 });
  f.fit(on({ eyeFt: HUMAN_EYE_FT / 2, largestEyeFt: HUMAN_EYE_FT }));
  expect(size).toEqual({ width: 3, height: 10 });
  f.fit(on());
  expect(size).toEqual({ width: 6, height: 10 });
});
it('reads a character file, and tells one that is none', () => {
  const human = [0x11, 1, 0, 0, 0, 24, 0x65, 0x0d, 0x80, 0x92, 0x80, 0x10, 0x71, 0x16, 0x82, 0x77, 0x58, 0x6a, 0x54, 0x46, 0x05, 0x82, 0xa2, 0x54, 0xc2, 0x72, 0x56, 0x14, 0x14, 0x00, 1, 0];
  const body = bodyOf(new Uint8Array(human))!;
  expect(body.eyeFt / HUMAN_EYE_FT).toBeCloseTo(1, 1);
  expect(body.middleFt / 3).toBeCloseTo(1, 1);
  expect(bodyOf(new Uint8Array(4))).toBeNull();
  expect(bodyOf(new Uint8Array(5000))).toBeNull();
});
it("sends a character's middle where they are the largest", () => {
  const read = { eyeFt: 7, middleFt: 4 };
  // Read for the players or for the largest of them.
  expect(sizesFor(7, null, read)).toEqual({ eyeFt: 7, largestMiddleFt: 4 });
  expect(sizesFor(HUMAN_EYE_FT, 7, read)).toEqual({ largestEyeFt: 7, largestMiddleFt: 4 });
  // As large as the default human, with a middle of their own.
  expect(sizesFor(HUMAN_EYE_FT, null, { eyeFt: HUMAN_EYE_FT, middleFt: 2.8 })).toEqual({ largestMiddleFt: 2.8 });
  // Others are larger.
  expect(sizesFor(7, 7.4, read)).toEqual({ eyeFt: 7, largestEyeFt: 7.4 });
  expect(sizesFor(7.4, 7, read)).toEqual({ eyeFt: 7.4 });
});
it('is kept with the ship, through its file', () => {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'T') as never);
  doc.apply(api.commandOf(api.setPlayers({ eyeFt: 2, largestEyeFt: 5 })));
  expect(doc.companion.rooms!.players).toEqual({ eyeFt: 2, largestEyeFt: 5 });
  doc.apply(api.commandOf(api.setPlayers({})));
  expect(doc.companion.rooms!.players).toBeUndefined();
  doc.apply(api.commandOf(api.setPlayers(sizesFor(7, null, { eyeFt: 7, middleFt: 4 }))));
  expect(doc.companion.rooms!.players).toEqual({ eyeFt: 7 });
});
