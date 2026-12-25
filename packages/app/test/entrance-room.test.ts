// SPDX-License-Identifier: MIT
// What Mark an entrance finds behind the hull (worker/interior/joints.ts doorwayAt), and what it says of it: the room it
// opens into, or the room that stands there too far away, which is not the same as no room.
import { expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import { entranceWords } from '../src/renderer/interior/entrance-tool';
import { outlineOf } from '../src/shared/joint-math';
import { TEXT } from '../src/shared/text';
import { doorwayAt } from '../src/worker/interior/joints';

const T = TEXT.interior.entrance;

/** A hull of 12 x 26 x 8 m, as getting-started's, with a room of 8 x `length` x 3 m in its middle, or none; what a point low on the stern finds. */
function atStern(length: number | null, height = -2.5) {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'First Ship') as never);
  doc.apply(api.commandOf(api.addPartOfType('Hull', { faces: api.box([-6 * M, -13 * M, -4 * M], [6 * M, 13 * M, 4 * M]) })));
  if (length !== null) {
    const frame = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, -3.5 * M, 0, 0, 0, 1] as unknown as api.Mat4;
    doc.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [8 * M, length * M, 3 * M], frame }, { name: 'Cabin' })));
  }
  const { widthFt, heightFt } = api.DOOR_PLAY_SIZES.hatch;
  const on = { design: doc.design, companion: doc.companion } as never;
  return doorwayAt(on, { of: 'entrance', on: { at: [0, -13 * M, height * M], normal: [0, -1, 0], part: 1 }, outline: outlineOf('square', [widthFt, heightFt], true), reachFt: 3, lineUpFt: null })!;
}

it('an entrance opens into the room right behind the hull', () => {
  const w = atStern(24);
  expect(w.names[0]).toBe('Cabin');
  expect(entranceWords(w)).toEqual([T.into('Cabin'), 'plain']);
});

it('a room that is there but too far behind the hull is named, with what to do, and never called missing', () => {
  const w = atStern(22);
  expect(w.from).toBeNull();
  expect(w.tooFar).toBe('Cabin');
  expect(entranceWords(w)).toEqual([T.tooFar('Cabin'), 'warning']);
});

it('a click above the ceiling of a room finds it too, near or too far', () => {
  for (const height of [-0.3, 0, 0.4]) {
    expect(atStern(24, height).names[0], `${height}`).toBe('Cabin');
    expect(atStern(22, height).tooFar, `${height}`).toBe('Cabin');
  }
});

it('no room behind the hull is said as such', () => {
  const w = atStern(null);
  expect(w.tooFar).toBeNull();
  expect(entranceWords(w)).toEqual([T.noRoom, 'warning']);
});
