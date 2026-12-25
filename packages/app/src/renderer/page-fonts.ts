// SPDX-License-Identifier: MIT
// The two bundled fonts, for the page's own core. The workers in Node read them from disk when a letter is first drawn
// (core-rs/src/host-files.ts); a page has no files, and its forms try an edit on the page before it is made (a new
// display or text on the Surface tab), so the page hands the bytes over at its start and to each core that replaces a
// failed one. Named by URL, so that the build ships them beside the page.
import { op } from '@drydock-soh/core-rs';

const FONTS = [
  ['lcars', new URL('../../../core-rs/assets/fonts/Antonio.ttf', import.meta.url)],
  ['sans', new URL('../../../core-rs/assets/fonts/Inter.ttf', import.meta.url)],
] as const;
/** What was fetched, kept for a core made later. */
const kept = new Map<'lcars' | 'sans', Uint8Array>();

/** Gives the page's core the bundled fonts: at once those fetched before, the others when they are read. */
export async function givePageFonts(): Promise<void> {
  await Promise.all(
    FONTS.map(async ([name, at]) => {
      try {
        let bytes = kept.get(name);
        if (!bytes) {
          const got = await fetch(at);
          if (!got.ok) throw new Error(String(got.status));
          kept.set(name, (bytes = new Uint8Array(await got.arrayBuffer())));
        }
        op('files.font', { name, bytes });
      } catch (err) {
        console.error(`the bundled font ${name} couldn't be read`, err);
      }
    }),
  );
}
