// SPDX-License-Identifier: MIT
// The guide's pages as the build put them in dist/about, in the folders they have in docs/ (scripts/third-party-notices.ts).
// Nothing else is ever handed to the reader window, so a link there can reach nothing else.
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { ReaderPage } from '../shared/report';

/** The pages outside docs/guide that the guide links to and that are written for the same reader. */
export const BESIDE_THE_GUIDE = Object.freeze(['getting-started.md', 'building-guide.md', 'claude-pane.md', 'texturing.md']);

export function guidePages(aboutDir: string): ReaderPage[] {
  let names: string[] = [];
  try {
    names = readdirSync(join(aboutDir, 'guide')).filter((f) => f.endsWith('.md')).sort();
  } catch {
    // A copy without the folder still has what is beside it.
  }
  return [...names.map((f) => `guide/${f}`), ...BESIDE_THE_GUIDE].flatMap((path) => {
    try {
      return [{ path, text: readFileSync(join(aboutDir, path), 'utf8') }];
    } catch {
      return [];
    }
  });
}
