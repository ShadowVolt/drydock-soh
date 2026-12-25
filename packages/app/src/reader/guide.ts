// SPDX-License-Identifier: MIT
// The reader window with the guide in it: the list of pages at the left, made from the headings and links of the front
// page, the page, the search and the way back. It has only the pages main sent, and goes to no other.
import '../shared/composing';
import { GUIDE_FRONT, type ReaderPage } from '../shared/report';
import { TEXT } from '../shared/text';
import { bare, markdown, resolveLink } from './markdown';
import { type Hit, search, sectionsOf, titleOf } from './search';

/** As many hits as are worth reading down; more words narrow them. */
const SHOWN = 40;

export interface GuideElements {
  back: HTMLButtonElement;
  contents: HTMLButtonElement;
  field: HTMLInputElement;
  list: HTMLElement;
  body: HTMLElement;
}

interface Entry {
  /** The heading of the front page it stands under, '' before the first. */
  group: string;
  label: string;
  path: string;
}

/** The front page's links, in its order: those under its headings, and before the first one those out of its folder. */
export function frontList(front: ReaderPage, has: (path: string) => boolean): Entry[] {
  const out: Entry[] = [{ group: '', label: titleOf(front), path: front.path }];
  const seen = new Set([front.path]);
  let group = '';
  for (const line of front.text.split(/\r?\n/)) {
    const head = /^##\s+(.*)$/.exec(line);
    if (head) group = bare(head[1]!);
    for (const [, label, href] of line.matchAll(/\[([^\]]*)\]\(([^)\s]*)\)/g)) {
      const to = resolveLink(front.path, href!);
      if (!to || !has(to.path) || seen.has(to.path) || (!group && to.path.startsWith('guide/'))) continue;
      seen.add(to.path);
      out.push({ group, label: bare(label!), path: to.path });
    }
  }
  return out;
}

const make = <K extends keyof HTMLElementTagNameMap>(tag: K, text = '', className = ''): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (text) e.textContent = text;
  if (className) e.className = className;
  return e;
};

export function guideView(pages: readonly ReaderPage[], at: string, el: GuideElements, open: (url: string) => void): void {
  const byPath = new Map(pages.map((p) => [p.path, p]));
  const front = byPath.get(GUIDE_FRONT);
  const entries = front ? frontList(front, (p) => byPath.has(p)) : [];
  // Searched in the list's order, then whatever the list doesn't name; the guide's own pages before those beside it, so that
  // of two hits of a kind the one written to be looked up is first.
  const listed = [...new Set([...entries.map((e) => e.path), ...byPath.keys()])];
  const sections = [...listed.filter((p) => p.startsWith('guide/')), ...listed.filter((p) => !p.startsWith('guide/'))].flatMap((p) => sectionsOf(byPath.get(p)!));

  let path = byPath.has(at) ? at : pages[0]!.path;
  let query = '';
  /** Where the page was scrolled to when the results took its place. */
  let under = 0;
  const past: { path: string; query: string; under: number; scroll: number }[] = [];
  let hits: { hit: Hit; a: HTMLElement }[] = [];
  const links = new Map<string, HTMLElement>();

  /** Arrow up and down among `among`; `above` gets the keys from the first. */
  const arrows = (e: KeyboardEvent, among: readonly HTMLElement[], above?: HTMLElement): void => {
    const step = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0;
    const i = among.indexOf(document.activeElement as HTMLElement);
    if (!step || e.altKey || i < 0) return;
    e.preventDefault();
    (among[i + step] ?? (step < 0 ? (above ?? among[i]!) : among[i]!)).focus();
  };

  const results = (): HTMLElement[] => {
    const found = search(sections, query, GUIDE_FRONT);
    hits = found.slice(0, SHOWN).map((hit) => {
      const s = hit.section;
      const a = make('a', '', 'hit');
      a.setAttribute('href', '#');
      const where = make('span', '', 'where');
      where.append(make('strong', s.page), ...(s.slug ? [make('span', ` › ${s.heading}`)] : []));
      a.append(where, make('span', hit.line, 'line'));
      a.addEventListener('click', (e) => {
        e.preventDefault();
        show(s.path, s.slug);
      });
      return { hit, a };
    });
    const said = !found.length ? TEXT.wiki.none(query.trim()) : found.length > SHOWN ? TEXT.wiki.first(SHOWN, found.length) : TEXT.wiki.found(found.length);
    return [make('p', said, 'count'), ...hits.map((h) => h.a)];
  };

  const render = (): void => {
    hits = [];
    el.body.classList.toggle('results', query !== '');
    el.body.replaceChildren(...(query ? results() : markdown(byPath.get(path)!.text, { open, pages: { has: (p) => byPath.has(p), show } }, path)));
    for (const [p, a] of links) {
      if (p === path && !query) {
        a.setAttribute('aria-current', 'page');
        a.scrollIntoView({ block: 'nearest' });
      } else a.setAttribute('aria-current', 'false');
      // Tab stops in the list once, at the page that is open; the arrows go from there.
      a.tabIndex = p === path ? 0 : -1;
    }
    el.back.disabled = past.length === 0;
  };

  function show(to: string, heading: string): void {
    past.push({ path, query, under, scroll: el.body.scrollTop });
    path = to;
    query = '';
    el.field.value = '';
    render();
    el.body.scrollTop = 0;
    if (heading && /^[\p{L}\p{N}_-]+$/u.test(heading)) el.body.querySelector(`[data-slug="${heading}"]`)?.scrollIntoView();
    el.body.focus({ preventScroll: true });
  }

  const back = (): void => {
    const was = past.pop();
    if (!was) return;
    ({ path, query, under } = was);
    el.field.value = query;
    render();
    el.body.scrollTop = was.scroll;
    el.body.focus({ preventScroll: true });
  };

  const typed = (): void => {
    const now = el.field.value.trim() ? el.field.value : '';
    if (now === query) return;
    const was = query;
    if (!was) under = el.body.scrollTop;
    query = now;
    render();
    el.body.scrollTop = now ? 0 : under;
  };

  const clear = (e: KeyboardEvent): void => {
    if (e.key !== 'Escape' || !el.field.value) return;
    // Escape closes the window only once there is no search to leave.
    e.preventDefault();
    el.field.value = '';
    typed();
    el.field.focus();
  };

  let group = '';
  let ul: HTMLElement | null = null;
  el.list.replaceChildren();
  el.list.setAttribute('aria-label', TEXT.wiki.pages);
  for (const entry of entries) {
    if (!ul || entry.group !== group) {
      group = entry.group;
      if (group) el.list.append(make('h2', group));
      ul = make('ul');
      el.list.append(ul);
    }
    const a = make('a', entry.label);
    a.setAttribute('href', '#');
    a.addEventListener('click', (e) => {
      e.preventDefault();
      if (entry.path !== path || query) show(entry.path, '');
    });
    links.set(entry.path, a);
    const li = make('li');
    li.append(a);
    ul.append(li);
  }

  el.back.textContent = TEXT.wiki.back;
  el.contents.textContent = TEXT.wiki.contents;
  el.contents.hidden = !front;
  el.field.placeholder = TEXT.wiki.search;
  el.field.setAttribute('aria-label', TEXT.wiki.search);
  el.back.addEventListener('click', back);
  el.contents.addEventListener('click', () => {
    if (path !== GUIDE_FRONT || query) show(GUIDE_FRONT, '');
  });
  el.field.addEventListener('input', typed);
  el.field.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && hits[0]) {
      e.preventDefault();
      show(hits[0].hit.section.path, hits[0].hit.section.slug);
    } else if (e.key === 'ArrowDown' && hits[0]) {
      e.preventDefault();
      hits[0].a.focus();
    } else clear(e);
  });
  el.body.addEventListener('keydown', (e) => {
    arrows(e, hits.map((h) => h.a), el.field);
    clear(e);
  });
  el.list.addEventListener('keydown', (e) => {
    const all = [...links.values()];
    arrows(e, all);
    if (e.key !== 'Home' && e.key !== 'End') return;
    e.preventDefault();
    all[e.key === 'Home' ? 0 : all.length - 1]!.focus();
  });
  document.addEventListener('keydown', (e) => {
    if (e.altKey && e.key === 'ArrowLeft') {
      e.preventDefault();
      back();
    } else if (((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') || (e.key === '/' && document.activeElement !== el.field)) {
      e.preventDefault();
      el.field.focus();
      el.field.select();
    }
  });

  render();
  el.body.focus({ preventScroll: true });
}
