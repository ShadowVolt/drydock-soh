// SPDX-License-Identifier: MIT
// What open_design says of a ship that lost its notes to a save outside Drydock: what the copy on this PC holds, and what
// was put back.
import { afterEach, beforeEach, expect, it } from 'vitest';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { addRoom, applyEdits, EMPTY_COMPANION, newDesign, PART_TYPES, saveDesign, writeCompanion } from '@drydock-soh/core/api';
import { notesHeld } from '@drydock-soh/core-rs';
import { CompanionCopies } from '../src/companion-inside';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { Session } from '../src/session';

let base: string;
beforeEach(() => void (base = mkdtempSync(join(tmpdir(), 'drydock-notes-'))));
afterEach(() => rmSync(base, { recursive: true, force: true }));

it('open_design counts what the copy holds, and what it put back', async () => {
  const d = applyEdits(newDesign('spacecraft', 'Tender'), [addRoom({ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' })]).design;
  const ship = join(base, 'Tender.SoH');
  writeFileSync(ship, saveDesign(d));
  const id = d.parts.find((p) => p.type === PART_TYPES.RoomVoid)!.id;
  const companion = { ...EMPTY_COMPANION, names: { [id]: 'Main hold' } };
  const s = new Session(rootedFiles(base));
  s.projectRoot = base;
  s.copies = new CompanionCopies(join(base, 'copies'));
  await s.copies.keep(ship, writeCompanion(companion), false);
  const open = tools.find((t) => t.name === 'open_design')!;
  const lost = await open.handler(s, { path: 'Tender.SoH' });
  expect(lost.text).toMatch(/has 1 named part: ask the user .* put_notes_back: true/);
  const back = await open.handler(s, { path: 'Tender.SoH', put_notes_back: true });
  expect(back.text).toMatch(/put back .*: 1 named part\./);
  expect(notesHeld(EMPTY_COMPANION)).toBe('only settings');
});
