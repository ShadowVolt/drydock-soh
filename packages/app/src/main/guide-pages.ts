// SPDX-License-Identifier: MIT
// The guide's pages as the build put them in dist/about, in the folders they have in docs/ (scripts/third-party-notices.ts).
// Nothing else is ever handed to the reader window, so a link there can reach nothing else.
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { ReaderPage } from '../shared/report';

/** The pages outside docs/guide that the guide links to and that are written for the same reader. */
export const BESIDE_THE_GUIDE = Object.freeze(['getting-started.md', 'building-guide.md', 'claude-pane.md', 'texturing.md']);

/** Front page path for the offline Mod Authoring Guide in the built-in reader window (matches GUIDE_FRONT so sidebar links resolve). */
export const MOD_GUIDE_FRONT = 'guide/README.md';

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

/**
 * Loads the bundled offline Mod Authoring Guide from `modDocsDir` (`README.md` + `docs/*.md`).
 * Maps `README.md` -> `guide/README.md` and `docs/<name>.md` -> `guide/docs/<name>.md` so the built-in
 * reader's table of contents and relative links work with zero network access.
 */
export function modGuidePages(modDocsDir: string): ReaderPage[] {
  const pages: ReaderPage[] = [];
  try {
    pages.push({ path: MOD_GUIDE_FRONT, text: readFileSync(join(modDocsDir, 'README.md'), 'utf8') });
  } catch {
    // Missing README.md still allows individual docs/*.md pages to be read.
  }
  try {
    const docNames = readdirSync(join(modDocsDir, 'docs')).filter((f) => f.endsWith('.md')).sort();
    for (const file of docNames) {
      try {
        pages.push({ path: `guide/docs/${file}`, text: readFileSync(join(modDocsDir, 'docs', file), 'utf8') });
      } catch {
        // Skip unreadable individual files.
      }
    }
  } catch {
    // Missing docs/ folder yields only README.md (or [] if absent).
  }
  return pages;
}
