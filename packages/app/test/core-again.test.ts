// SPDX-License-Identifier: MIT
// Main's core fails in a call: that call throws, the log says why, and the next call runs in a new core.
import { EMPTY_COMPANION, libraryIdOfText, writeCompanion, type Companion } from '@drydock-soh/core/api';
import { CoreLost, op } from '@drydock-soh/core-rs';
import { expect, it } from 'vitest';
import { coreAgain } from '../src/main/core-again';

it('a core that failed is replaced with the next call', async () => {
  const id = 'f3b0c442-98fc-4c14-9afb-f4c8996fb924';
  const text = writeCompanion({ ...EMPTY_COMPANION, library: { id, next: 1, props: {} } } as Companion);
  const said: string[] = [];
  const stop = coreAgain((m) => void said.push(m));
  // An argument that grows while it is written ends the module, as a trap does.
  let n = 0;
  const grows = { get file() { return new Array((n += 40)).fill(0); } };
  expect(() => op('mirror.load', grows as never)).toThrow(CoreLost);
  expect(() => libraryIdOfText(text), 'not before the failed call is over').toThrow(CoreLost);
  await Promise.resolve();
  expect(said).toHaveLength(1);
  expect(said[0]).toContain('changed while it was written');
  expect(libraryIdOfText(text)).toBe(id);
  // The empty companion is a new one in the new core.
  expect(writeCompanion({ ...EMPTY_COMPANION, library: { id, next: 1, props: {} } } as Companion)).toBe(text);
  stop();
});
