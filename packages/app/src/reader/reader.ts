// SPDX-License-Identifier: MIT
// The reader window's page (reader.html): a title, a line under it, the text, and Copy and Close; or, for the guide, its
// pages with their list and search (guide.ts). Markdown is laid out (markdown.ts); everything is set as text, never as HTML.
import '../shared/composing';
import { type ReaderBridge, zoomStep } from '../shared/report';
import { TEXT } from '../shared/text';
import { guideView } from './guide';
import { markdown } from './markdown';

declare global {
  interface Window {
    drydockReader: ReaderBridge;
  }
}

const bridge = window.drydockReader;

void bridge.doc().then((d) => {
  document.getElementById('title')!.textContent = d.title;
  document.getElementById('note')!.textContent = d.note;
  const body = document.getElementById('body')!;
  body.classList.toggle('markdown', d.markdown);
  const open = (url: string): void => bridge.open(url);
  if (d.pages) {
    document.querySelector('header')!.hidden = true;
    document.getElementById('bar')!.hidden = false;
    document.getElementById('list')!.hidden = false;
  } else if (d.markdown) body.replaceChildren(...markdown(d.text, { open }));
  else body.replaceChildren(Object.assign(document.createElement('pre'), { textContent: d.text }));
  const copy = document.getElementById('copy') as HTMLButtonElement;
  copy.hidden = !d.copy;
  copy.textContent = TEXT.report.copy;
  copy.addEventListener('click', () => {
    bridge.copy();
    copy.textContent = TEXT.report.copied;
  });
  const close = document.getElementById('close')!;
  close.textContent = TEXT.report.close;
  close.addEventListener('click', () => bridge.close());
  if (!d.pages) return close.focus();
  // Last, so that the keys end up on the page, where the arrows scroll it.
  const el = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;
  guideView(d.pages, d.at!, { back: el('back'), contents: el('contents'), field: el('search'), list: el('list'), body }, open);
});
/** How far the wheel has turned since the last step: a touchpad sends many small turns. */
let turned = 0;
document.addEventListener(
  'wheel',
  (e) => {
    if (zoomStep(e) === null) return;
    e.preventDefault();
    turned += e.deltaY;
    // A notch of a mouse's wheel is 100 at 100 percent and a third of that at 300.
    if (Math.abs(turned) < 30) return;
    bridge.zoom(turned < 0 ? 1 : -1);
    turned = 0;
  },
  { passive: false },
);
document.addEventListener('keydown', (e) => {
  const step = zoomStep(e);
  if (step !== null) {
    e.preventDefault();
    bridge.zoom(step);
  }
  if (e.key === 'Escape' && !e.defaultPrevented) bridge.close();
});
