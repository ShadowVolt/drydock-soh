// SPDX-License-Identifier: MIT
// The part of Markdown the guide is written in, made into elements: headings, paragraphs, bold, `code`, numbered and
// bulleted lists, tables, code blocks, links and pictures. Comments are left out. Every word is set as text, never as HTML.

/** Where the packaged pictures are from reader.html: dist/about, beside dist/renderer. */
const ABOUT = '../about/';
/** A picture the page may show: one of the packaged ones, by a path that stays among them (asked of the resolved path). */
const PICTURE = /^pictures\/(?:[\w-]+\/)*[\w-]+\.webp$/;
const INLINE = /!\[([^\]]*)\]\(([^)\s]*)\)|\[((?:[^\][]|\[[^\]]*\])*)\]\(([^)\s]*)\)|\*\*(.+?)\*\*|`([^`]+)`/;
/** A picture by itself on its line: it stands alone, outside any list, at the page's width. */
const ALONE = /^\s*!\[[^\]]*\]\([^)\s]*\)\s*$/;
const ITEM = /^\s*(?:[-*]|(\d+)\.)\s+(.*)$/;

export interface Links {
  /** Opens a web address outside Drydock. */
  open(url: string): void;
  /** The other pages there are to go to; left out where the text stands alone. */
  pages?: {
    has(path: string): boolean;
    /** `heading` is a heading's slug, or '' for the top of the page. */
    show(path: string, heading: string): void;
  };
}

/**
 * Where `href`, written on the page at `from`, points: a path from the top of the packaged folder and a heading's slug.
 * Null when it isn't a path there: an address with a scheme, one from a root, or one that climbs out.
 */
export function resolveLink(from: string, href: string): { path: string; heading: string } | null {
  const hash = href.indexOf('#');
  const file = hash < 0 ? href : href.slice(0, hash);
  const heading = hash < 0 ? '' : href.slice(hash + 1);
  if (file === '') return { path: from, heading };
  if (/^\/|[\\:]/.test(file)) return null;
  const out = from.split('/').slice(0, -1);
  for (const part of file.split('/')) {
    if (part === '..') {
      if (!out.length) return null;
      out.pop();
    } else if (part !== '.' && part !== '') out.push(part);
  }
  return { path: out.join('/'), heading };
}

const make = (tag: string, className = ''): HTMLElement => {
  const e = document.createElement(tag);
  if (className) e.className = className;
  return e;
};

/** A heading's name for a link within the page, made as GitHub makes it, so the same link works there. */
export const slug = (words: string): string =>
  words.toLowerCase().replace(/[^\p{L}\p{N} _-]/gu, '').replace(/ /g, '-');

/** `s` without its marks, for a heading's name and for searching. */
export const bare = (s: string): string => s.replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/\*\*|`/g, '');

/** `at` is the page's own path, which its links and pictures are written against. */
export function markdown(text: string, links: Links, at = ''): HTMLElement[] {
  const out: HTMLElement[] = [];
  const named = new Map<string, HTMLElement>();

  const link = (words: string, to: string, into: HTMLElement): void => {
    const web = /^https:\/\//.test(to);
    const there = web ? null : resolveLink(at, to);
    const page = there !== null && links.pages?.has(there.path) ? there : null;
    // A link to a page that isn't here has nothing to open: its words stand alone.
    if (!web && !page && !to.startsWith('#')) return inline(words, into);
    const a = make('a');
    a.setAttribute('href', to);
    a.addEventListener('click', (e) => {
      e.preventDefault();
      if (web) links.open(to);
      else if (page) links.pages!.show(page.path, page.heading);
      else named.get(to.slice(1))?.scrollIntoView();
    });
    inline(words, a);
    into.append(a);
  };

  function inline(s: string, into: HTMLElement): void {
    for (let rest = s; rest !== ''; ) {
      const m = INLINE.exec(rest);
      if (!m) return void into.append(document.createTextNode(rest));
      if (m.index > 0) into.append(document.createTextNode(rest.slice(0, m.index)));
      const [all, alt, src, words, to, strong, code] = m;
      if (src !== undefined) {
        const picture = resolveLink(at, src)?.path ?? '';
        if (PICTURE.test(picture)) {
          const img = make('img') as HTMLImageElement;
          img.alt = alt!;
          img.src = ABOUT + picture;
          into.append(img);
        } else into.append(document.createTextNode(alt!));
      } else if (to !== undefined) link(words!, to, into);
      else {
        const e = make(strong !== undefined ? 'strong' : 'code');
        if (strong !== undefined) inline(strong, e);
        else e.textContent = code!;
        into.append(e);
      }
      rest = rest.slice(m.index + all.length);
    }
  }

  const block = (tag: string, s: string, className = ''): HTMLElement => {
    const e = make(tag, className);
    inline(s, e);
    out.push(e);
    return e;
  };

  let list: HTMLElement | null = null;
  /** The open list's last item and its words so far: a line indented under it goes on with them. */
  let item: { el: HTMLElement; words: string } | null = null;
  let para: string[] = [];
  let rows: string[][] = [];
  let code: string[] | null = null;
  const endItem = (): void => {
    if (item) inline(item.words, item.el);
    item = null;
  };
  const flush = (): void => {
    endItem();
    list = null;
    if (para.length) block('p', para.join(' '));
    para = [];
    if (rows.length) {
      const table = make('table');
      // The second row is the rule under the head, not a row.
      const ruled = rows.length > 1 && rows[1]!.every((c) => /^:?-+:?$/.test(c));
      rows.forEach((cells, i) => {
        if (ruled && i === 1) return;
        const tr = make('tr');
        for (const c of cells) {
          const cell = make(ruled && i === 0 ? 'th' : 'td');
          inline(c, cell);
          tr.append(cell);
        }
        table.append(tr);
      });
      out.push(table);
    }
    rows = [];
  };

  // Comments go first: one may run over several lines.
  for (const line of text.replace(/<!--[\s\S]*?-->/g, '').split(/\r?\n/)) {
    if (line.trimStart().startsWith('```')) {
      if (code === null) {
        flush();
        code = [];
      } else {
        const pre = make('pre');
        pre.textContent = code.join('\n');
        out.push(pre);
        code = null;
      }
      continue;
    }
    if (code !== null) {
      code.push(line);
      continue;
    }
    const head = /^(#{1,4})\s+(.*)$/.exec(line);
    const li = ITEM.exec(line);
    if (line.trimStart().startsWith('|')) {
      if (!rows.length) flush();
      rows.push(line.trim().replace(/^\||\|$/g, '').split('|').map((c) => c.trim()));
    } else if (head) {
      flush();
      const h = block(`h${head[1]!.length + 1}`, head[2]!);
      const name = slug(bare(head[2]!));
      h.dataset.slug = name;
      named.set(name, h);
    } else if (ALONE.test(line)) {
      flush();
      block('p', line.trim(), 'picture');
    } else if (li) {
      const tag = li[1] === undefined ? 'ul' : 'ol';
      if (para.length || rows.length || list === null || list.tagName.toLowerCase() !== tag) {
        flush();
        list = make(tag);
        // A list that goes on after a picture or a paragraph keeps its numbers.
        if (li[1] !== undefined) list.setAttribute('start', li[1]);
        out.push(list);
      }
      endItem();
      item = { el: make('li'), words: li[2]! };
      list.append(item.el);
    } else if (line.trim() === '') flush();
    else if (item && /^\s/.test(line)) item.words += ` ${line.trim()}`;
    else {
      if (list || rows.length) flush();
      para.push(line.trim());
    }
  }
  flush();
  return out;
}
