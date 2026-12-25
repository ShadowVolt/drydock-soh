// SPDX-License-Identifier: MIT
// What Drydock keeps inside a ship's file, for tests that look at a save or make a file another way than a save does.
import { readFileSync, writeFileSync } from 'node:fs';
import { splitSoh, withCompanion } from '../../src/companion-inside';

/** The companion's text inside the ship file at `path`; null when it has none. */
export const textInside = (path: string): string | null => splitSoh(new Uint8Array(readFileSync(path))).text;

/** Writes the ship of the file at `from` to `to` with `text` inside, in place of what it had. */
export function putInside(to: string, text: string, from = to): void {
  writeFileSync(to, withCompanion(splitSoh(new Uint8Array(readFileSync(from))).design, text));
}
