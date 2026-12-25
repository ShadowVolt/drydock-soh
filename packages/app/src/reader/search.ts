// SPDX-License-Identifier: MIT
// The guide's search: over its sections, a section being a heading with its text. All the words typed must be in one
// section, each at the start of a word, in any case. A few dozen pages need no index.
import type { ReaderPage } from '../shared/report';
import { bare, slug } from './markdown';

export interface Section {
  path: string;
  /** The page's title. */
  page: string;
  /** The heading's words; for the text above the first heading under the title, the title. */
  heading: string;
  /** The heading's name to scroll to, '' for the top of the page. */
  slug: string;
  /** The text's lines without their marks. */
  lines: string[];
}

export interface Hit {
  section: Section;
  /** The text round the first word found. */
  line: string;
}

/** A line of the snippet is cut to about this many letters. */
const AROUND = 130;

const plain = (line: string): string => {
  const t = line.trim();
  if (/^\|[\s:|-]+\|$/.test(t)) return '';
  const cells = t.startsWith('|') ? t.replace(/^\||\|$/g, '').split('|').map((c) => c.trim()).join(' · ') : t.replace(/^(?:[-*]|\d+\.)\s+/, '');
  return bare(cells);
};

/** The title of a page: its first `#` heading. */
export const titleOf = (page: ReaderPage): string => bare(/^#\s+(.*)$/m.exec(page.text)?.[1] ?? page.path);

export function sectionsOf(page: ReaderPage): Section[] {
  const title = titleOf(page);
  let now: Section = { path: page.path, page: title, heading: title, slug: '', lines: [] };
  const out = [now];
  let code = false;
  for (const line of page.text.replace(/<!--[\s\S]*?-->/g, '').split(/\r?\n/)) {
    if (line.trimStart().startsWith('```')) {
      code = !code;
      continue;
    }
    const head = code ? null : /^(#{1,4})\s+(.*)$/.exec(line);
    if (head) {
      const words = bare(head[2]!);
      if (head[1] === '#' && out.length === 1 && !now.lines.length) continue;
      now = { path: page.path, page: title, heading: words, slug: slug(words), lines: [] };
      out.push(now);
    } else {
      const s = code ? line.trim() : plain(line);
      if (s) now.lines.push(s);
    }
  }
  return out;
}

/** A word typed, found only where a word starts. */
const starts = (word: string): RegExp => new RegExp(`${/^[\p{L}\p{N}]/u.test(word) ? '(?<![\\p{L}\\p{N}])' : ''}${word.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`, 'iu');

/** Hits in a page's title come first, then in headings, then in text; `last` is a page that comes after all of them. */
export function search(sections: readonly Section[], query: string, last = ''): Hit[] {
  const words = query.split(/\s+/).filter(Boolean).map(starts);
  if (!words.length) return [];
  const all = (s: string): boolean => words.every((w) => w.test(s));
  const found: { rank: number; hit: Hit }[] = [];
  for (const section of sections) {
    if (!all([section.heading, ...section.lines].join('\n'))) continue;
    const rank = section.path === last ? 3 : section.slug === '' && all(section.page) ? 0 : all(section.heading) ? 1 : 2;
    const line = section.lines.find((l) => words.some((w) => w.test(l))) ?? section.lines[0] ?? '';
    const at = Math.min(...words.map((w) => w.exec(line)?.index ?? Infinity));
    // From a word's start, some way before the first hit, when the line is too long to show from its own.
    const from = at === Infinity || at < AROUND / 2 ? 0 : line.lastIndexOf(' ', at - 40) + 1;
    const cut = line.length - from > AROUND ? `${line.slice(from, line.lastIndexOf(' ', from + AROUND))}…` : line.slice(from);
    found.push({ rank, hit: { section, line: from ? `…${cut}` : cut } });
  }
  // A sort keeps the pages' order within a rank.
  return found.sort((a, b) => a.rank - b.rank).map((f) => f.hit);
}
