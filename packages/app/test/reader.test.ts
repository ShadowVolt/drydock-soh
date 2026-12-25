// SPDX-License-Identifier: MIT
// The reader window's page: the guide's Markdown made into elements a person can read, and what a link of it may open.
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { guidePages } from '../src/main/guide-pages';
import { ReaderWindows, type ReaderWindowLike } from '../src/main/reader-window';
import { guideView } from '../src/reader/guide';
import { markdown, resolveLink } from '../src/reader/markdown';
import { search, sectionsOf } from '../src/reader/search';
import { GUIDE_FRONT, READER_CHANNELS, zoomStep } from '../src/shared/report';
import { TEXT } from '../src/shared/text';
import { type FakeEl, installFakeDom } from './helpers/fake-dom';

const PAGE = `# Title

Press **Shift+A** and \`8\`, then [make it](#1-make-the-hull), see the [app guide](app-guide.md#add) or [the site](https://example.org/x).

<!-- Picture: not yet
made. -->

## 1. Make the hull

| Word | Meaning |
|---|---|
| Part | One **piece**. |

1. First.
2. Second,
   which goes on.

![The hull](pictures/first-ship/01-hull.webp)

3. Third ![away](https://example.org/a.png) ![out](pictures/../../x.webp).
`;

describe("the reader's Markdown", () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  const laid = (text: string, open: (url: string) => void = () => undefined) => {
    const root = document.createElement('main') as unknown as FakeEl;
    root.append(...(markdown(text, { open }) as unknown as FakeEl[]));
    return root;
  };

  it('keeps bold, keys, tables and pictures, leaves comments out, and a list goes on after a picture', () => {
    const root = laid(PAGE);
    expect(root.text()).not.toMatch(/\*\*|`|\||<!--|Picture|\]\(/);
    expect(root.querySelectorAll('strong').map((e) => e.text())).toEqual(['Shift+A', 'piece']);
    expect(root.querySelectorAll('code').map((e) => e.text())).toEqual(['8']);
    expect([root.querySelectorAll('th').map((e) => e.text()), root.querySelectorAll('td').map((e) => e.text())]).toEqual([['Word', 'Meaning'], ['Part', 'One piece.']]);
    expect(root.querySelectorAll('ol').map((e) => [e.attrs.start, e.children.map((c) => c.text())])).toEqual([['1', ['First.', 'Second, which goes on.']], ['3', ['Third away out.']]]);
    // Only a packaged picture is shown; any other is its words.
    expect(root.querySelectorAll('img').map((e) => [e.src, e.alt])).toEqual([['../about/pictures/first-ship/01-hull.webp', 'The hull']]);
  });

  it('a link jumps within the page or opens outside; one to another page is its words', () => {
    const opened: string[] = [];
    const root = laid(PAGE, (url) => void opened.push(url));
    const [jump, web, ...more] = root.querySelectorAll('a');
    expect([jump!.text(), web!.text(), more.length]).toEqual(['make it', 'the site', 0]);
    expect(root.text()).toContain('see the app guide or');
    let jumped = 0;
    root.querySelector('h3')!.scrollIntoView = () => void jumped++;
    jump!.click();
    web!.click();
    expect([jumped, opened]).toEqual([1, ['https://example.org/x']]);
  });

  it('the guide as it is leaves no mark of Markdown on the page', () => {
    const guide = readFileSync(join(__dirname, '..', '..', '..', 'docs', 'getting-started.md'), 'utf8');
    // The backquote is a key the guide names (Ctrl+`), and stays.
    expect(laid(guide).text().replaceAll('Ctrl+`', '')).not.toMatch(/\*\*|`|\|---|<!--|\]\(/);
  });
});

const WIKI = join(__dirname, 'wiki');

describe("the guide's pages", () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  const el = (tag: string): FakeEl => document.createElement(tag) as unknown as FakeEl;
  const opened = (at = GUIDE_FRONT) => {
    const els = { back: el('button'), contents: el('button'), field: el('input'), list: el('nav'), body: el('main') };
    guideView(guidePages(WIKI), at, els as unknown as Parameters<typeof guideView>[2], () => undefined);
    const link = (words: string, within: FakeEl = els.body): FakeEl => within.querySelectorAll('a').find((a) => a.text() === words)!;
    const title = (): string => els.body.querySelector('h2')?.text() ?? '';
    const type = (words: string): void => {
      els.field.value = words;
      els.field.fire('input');
    };
    const key = (k: string, extra: Record<string, unknown> = {}): void => void document.dispatchEvent({ type: 'keydown', key: k, preventDefault: () => undefined, ...extra } as unknown as Event);
    return { ...els, link, title, type, key };
  };

  it('lists the front page under its headings, follows links to pages and headings, and goes back', () => {
    const g = opened();
    expect(g.list.querySelectorAll('h2').map((e) => e.text())).toEqual(['Rooms and crew', 'Also']);
    expect(g.list.querySelectorAll('a').map((e) => e.text())).toEqual(['The Drydock guide', 'Getting started', 'Doors', 'Entrances', 'Preferences']);
    expect([g.title(), g.back.disabled]).toEqual(['The Drydock guide', true]);
    const at: string[] = [];
    const scrolls = Object.getPrototypeOf(g.body) as FakeEl;
    const plain = scrolls.scrollIntoView;
    scrolls.scrollIntoView = function (this: FakeEl) {
      if (this.dataset.slug) at.push(this.dataset.slug);
    };
    g.link('Doors').click();
    expect([g.title(), g.link('Doors', g.list).attrs['aria-current']]).toEqual(['Doors', 'page']);
    g.body.scrollTop = 40;
    g.link('Entrances').click();
    scrolls.scrollIntoView = plain;
    expect([g.title(), at]).toEqual(['Entrances', ['try-a-ship-in-a-bay']]);
    g.key('ArrowLeft', { altKey: true });
    expect([g.title(), g.body.scrollTop]).toEqual(['Doors', 40]);
    g.back.click();
    expect([g.title(), g.back.disabled]).toEqual(['The Drydock guide', true]);
    // Tab stops in the list at the open page alone.
    expect(g.list.querySelectorAll('a').map((a) => a.tabIndex)).toEqual([0, -1, -1, -1, -1]);
  });

  it("goes nowhere that isn't one of the pages", () => {
    expect(['../../secret.md', '/etc/passwd', 'file:///c', 'C:\\x.md', 'a\\..\\b.md'].map((to) => resolveLink('guide/doors.md', to))).toEqual([null, null, null, null, null]);
    expect(resolveLink('guide/doors.md', '../claude-pane.md#x')).toEqual({ path: 'claude-pane.md', heading: 'x' });
    const g = opened('guide/doors.md');
    expect(g.body.querySelectorAll('a').map((a) => a.text())).toEqual(['Entrances']);
    expect(g.body.text()).toContain('Away, up, root, file, gone, tools.');
    expect(g.body.querySelectorAll('img').map((i) => i.src)).toEqual(['../about/pictures/guide/door.webp']);
  });

  it('finds the words by their starts, titles first, and Enter opens the first hit at its heading', () => {
    const sections = guidePages(WIKI).flatMap(sectionsOf);
    expect(search(sections, 'door').map((h) => `${h.section.path} ${h.section.slug}`).slice(0, 2)).toEqual(['guide/doors.md ', 'guide/doors.md put-a-door-in-a-wall']);
    expect(search(sections, 'oor')).toEqual([]);
    const g = opened('getting-started.md');
    let at = '';
    const scrolls = Object.getPrototypeOf(g.body) as FakeEl;
    const plain = scrolls.scrollIntoView;
    scrolls.scrollIntoView = function (this: FakeEl) {
      if (this.dataset.slug) at = this.dataset.slug;
    };
    g.type('HING leaf');
    expect(g.body.querySelectorAll('a').map((a) => a.text())).toEqual(['Doors › Watch it movePlay opens the door. The leaf swings on a hinge.']);
    g.field.fire('keydown', { key: 'Enter' });
    scrolls.scrollIntoView = plain;
    expect([g.title(), at, g.field.value]).toEqual(['Doors', 'watch-it-move', '']);
    // Back is to the search, then to the page under it.
    g.back.click();
    expect([g.field.value, g.body.querySelectorAll('a').length]).toEqual(['HING leaf', 1]);
    g.field.fire('keydown', { key: 'Escape' });
    expect([g.field.value, g.title()]).toEqual(['', 'Getting started']);
    // Of two hits of a kind, the guide's own page comes before one beside it, though the list has that one higher.
    g.type('ramp');
    expect(g.body.querySelectorAll('strong').map((e) => e.text())).toEqual(['Entrances', 'Getting started', 'The Drydock guide']);
    g.type('zeppelin');
    expect(g.body.text()).toBe(TEXT.wiki.none('zeppelin'));
  });

  it('no page of the guide leaves a mark of Markdown on the page', () => {
    const docs = join(__dirname, '..', '..', '..', 'docs');
    const root = existsSync(join(docs, 'guide')) ? docs : WIKI;
    const names = readdirSync(join(root, 'guide')).filter((f) => f.endsWith('.md'));
    for (const name of names) {
      const main = el('main');
      main.append(...(markdown(readFileSync(join(root, 'guide', name), 'utf8'), { open: () => undefined }, `guide/${name}`) as unknown as FakeEl[]));
      expect(main.text().replaceAll('Ctrl+`', ''), name).not.toMatch(/\*\*|`|\|---|<!--|\]\(/);
    }
  });
});

describe('a reader window', () => {
  it('opens only a web address its own text links to', () => {
    const opened: string[] = [];
    const win: ReaderWindowLike = { webContents: { mainFrame: {} }, isDestroyed: () => false, close: () => undefined, on: () => undefined };
    const readers = new ReaderWindows({ create: () => win, copy: () => undefined, open: (url) => void opened.push(url) });
    let ask: (e: unknown, url?: unknown) => unknown = () => undefined;
    readers.register({ handle: () => undefined, on: (channel, fn) => void (channel === READER_CHANNELS.open && (ask = fn as typeof ask)) });
    readers.show({ title: 'Guide', note: '', text: '[site](https://example.org/x) [file](file:///c)', markdown: true, copy: false });
    const from = { sender: win.webContents, senderFrame: win.webContents.mainFrame };
    for (const url of ['https://example.org/x', 'https://example.org/other', 'file:///c', 7]) ask(from, url);
    ask({ sender: {}, senderFrame: {} }, 'https://example.org/x');
    expect(opened).toEqual(['https://example.org/x']);
    // With pages, a web address is ours if any of them links to it.
    readers.show({ title: 'Guide', note: '', text: '', markdown: true, copy: false, pages: [{ path: GUIDE_FRONT, text: '[a](https://example.org/a)' }], at: GUIDE_FRONT });
    for (const url of ['https://example.org/a', 'https://example.org/b']) ask(from, url);
    expect(opened).toEqual(['https://example.org/x', 'https://example.org/a']);
  });

  it('makes its text larger, smaller and as it was, from 50 to 300 percent, and keeps the size', () => {
    let kept = 100;
    const sizes: number[] = [];
    const win: ReaderWindowLike = { webContents: { mainFrame: {}, setZoomFactor: (f: number) => void sizes.push(f) }, isDestroyed: () => false, close: () => undefined, on: () => undefined };
    const readers = new ReaderWindows({ create: () => win, copy: () => undefined, open: () => undefined, zoom: { read: () => kept, save: (p) => void (kept = p) } });
    const asked = new Map<string, (e: unknown, x?: unknown) => unknown>();
    type Ask = (e: unknown, x?: unknown) => unknown;
    readers.register({ handle: (c, fn) => void asked.set(c, fn as Ask), on: (c, fn) => void asked.set(c, fn as Ask) });
    readers.show({ title: 'Guide', note: '', text: '', markdown: true, copy: false });
    const from = { sender: win.webContents, senderFrame: win.webContents.mainFrame };
    const press = (e: { key?: string; deltaY?: number; ctrlKey?: boolean }) => {
      const step = zoomStep({ ctrlKey: true, metaKey: false, altKey: false, ...e });
      if (step !== null) asked.get(READER_CHANNELS.zoom)!(from, step);
      return kept;
    };
    expect([press({ key: '=' }), press({ deltaY: -100 }), press({ key: '-' }), press({ key: '0' }), press({ deltaY: 100 }), press({ key: '+', ctrlKey: false })]).toEqual([110, 125, 110, 100, 90, 90]);
    for (let i = 0; i < 12; i++) press({ key: '+' });
    expect(kept).toBe(300);
    for (let i = 0; i < 12; i++) press({ key: '-' });
    expect([kept, sizes.at(-1)]).toEqual([50, 0.5]);
    // A window opened later starts at the size kept.
    asked.get(READER_CHANNELS.doc)!(from);
    expect(sizes.at(-1)).toBe(0.5);
  });
});
