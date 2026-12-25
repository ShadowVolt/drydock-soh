// SPDX-License-Identifier: MIT
// In this room: what core says of an engineer's station with no module is a note, not a trouble; the panel knows it by its words.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, it } from 'vitest';
import { CORE_ENGINEER_TUNES } from '../src/renderer/interior/column/card-uses';

it("an engineer's station with no module: the panel knows it by the sentence core says", () => {
  const uses = readFileSync(join(__dirname, '..', '..', 'core-rs', 'rust', 'src', 'interior', 'uses.rs'), 'utf8');
  expect(uses).toContain(`"${CORE_ENGINEER_TUNES}"`);
});
