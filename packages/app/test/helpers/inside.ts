// SPDX-License-Identifier: MIT
// What Drydock keeps inside a ship's file, for tests that look at a save or make a file another way than a save does.
import { readFileSync, writeFileSync } from 'node:fs';
import { op } from '@drydock-soh/core-rs';
import { companionPathOf } from '@drydock-soh/core/api';
import { splitSoh, withCompanion } from '../../../tools/src/companion-inside';

const apart = (path: string): ReturnType<typeof splitSoh> => splitSoh(new Uint8Array(readFileSync(path)));

/** The companion's text inside the ship file at `path`; null when it has none. */
export const textInside = (path: string): string | null => apart(path).text;

/** The same for a file whose design is no real one, but `length` bytes a test made up. */
export const textBehind = (path: string, length: number): string | null => op('inside.read', { tail: new Uint8Array(readFileSync(path)).slice(length) }).text;

/** Writes the ship of the file at `from` to `to` with `text` inside, in place of what it had. */
export function putInside(to: string, text: string, from = to): void {
  writeFileSync(to, withCompanion(apart(from).design, text));
}

/** Makes the ship file at `path` one an older Drydock saved: its companion in a file beside it, and nothing inside. */
export function asOlder(path: string): void {
  const { design, text } = apart(path);
  if (text === null) return;
  writeFileSync(companionPathOf(path), text);
  writeFileSync(path, design);
}
