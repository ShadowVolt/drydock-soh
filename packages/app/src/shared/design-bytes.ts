// SPDX-License-Identifier: MIT
// A design as bytes between the app's windows and threads. The game's part of a file has no place for joined faces, so
// api.saveDesign and api.loadDesign lose them: these keep them, behind the design as a ship's file does.
import * as api from '@drydock-soh/core/api';
import { op } from '@drydock-soh/core-rs';

/** `d` with its joined faces. `version` 1 isn't packed, which is quicker between two threads. */
export const designBytes = (d: api.Design, version: 1 | 2 = 2): Uint8Array => op('inside.bytes', { design: d as never, version });

/** The design of such bytes or of a whole ship file. Refuses what api.loadDesign refuses. */
export const designFrom = (bytes: Uint8Array): api.Design => op('inside.design', { bytes }) as unknown as api.Design;

/** The font files a design's texts and screen styles name, each once. */
export function fontsOf(c: api.Companion): { file: string; sha256: string }[] {
  const out = new Map<string, { file: string; sha256: string }>();
  const todo: unknown[] = [c.surface?.stacks, c.surface?.screenStyles];
  while (todo.length) {
    const v = todo.pop();
    if (v === null || typeof v !== 'object') continue;
    const { file, sha256 } = v as { file?: unknown; sha256?: unknown };
    if (typeof file === 'string' && typeof sha256 === 'string' && /\.(ttf|otf)$/i.test(file)) out.set(`${sha256} ${file}`, { file, sha256 });
    todo.push(...Object.values(v));
  }
  return [...out.values()];
}

/** A prop library as main read it: the game's bytes, and the companion's text that was with them. `beside`: its sheets' layers and fonts, from its textures folder. */
export function libraryFrom(bytes: Uint8Array, companionText: string, path: string, beside: Pick<api.LibraryInput, 'layers' | 'fonts'> = {}): api.LibraryInput {
  const { design, companion } = op('inside.takeIn', { design: api.loadDesign(bytes) as never, text: companionText });
  return { design: design as unknown as api.Design, companion: companion as unknown as api.Companion, path, ...(beside.layers ? { layers: beside.layers } : {}), ...(beside.fonts ? { fonts: beside.fonts } : {}) };
}
