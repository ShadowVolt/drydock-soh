// SPDX-License-Identifier: MIT
// The list of what was asked of a document is held to a size, not only to a count (src/api/core.ts).
import { expect, it } from 'vitest';
import * as api from '../src/api/index';
import { askedSoFar } from '../src/api/core';

it('lets the oldest asks go past 32 MB of plain values, never the open', () => {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Asked') as never);
  const label = (i: number): string => `${i}`.padEnd(1_000_000, ' ');
  for (let i = 0; i < 20; i++) doc.apply(api.commandOfEdits([api.setDesignProperties({ name: `Asked ${i}` })], label(i)));
  const list = askedSoFar(doc as never);
  expect(list[0]!.op).toBe('doc.open');
  // Two bytes a character: 16 labels are 32,000,000 bytes and a little, under the 33,554,432.
  expect(list.slice(1).map((a) => parseInt((a.ask as { label: string }).label))).toEqual(Array.from({ length: 16 }, (_, k) => k + 4));
});
