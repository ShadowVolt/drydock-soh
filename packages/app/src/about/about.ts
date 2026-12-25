// SPDX-License-Identifier: MIT
// The About page (about.html): the logo, name, tagline, version and build, then a short heading a section: License,
// Shores of Hazeron (the credit and the NOTICE), OpenShores and Other software (the third-party notices), with the
// fan-made line in the footer. Each long text sits collapsed in a <details>. Every text is set as textContent (none is
// parsed as HTML), and the page's only ways out are main's: open(link) by a name from
// ABOUT_LINKS, and close.
import type { UpdateStatus } from '../shared/update';
import { TEXT } from '../shared/text';
import type { AboutBridge, AboutInfo, AboutLink } from '../shared/ipc';
import { drawUpdate } from './update-row';

declare global {
  interface Window {
    drydockAbout: AboutBridge;
  }
}

const bridge = window.drydockAbout;
const A = TEXT.about;

const $ = (id: string): HTMLElement => document.getElementById(id)!;
const el = <K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...kids: (Node | string)[]): HTMLElementTagNameMap[K] => {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids);
  return e;
};

/** A collapsed long text under its summary line. */
const long = (summary: string, text: string, id: string): HTMLDetailsElement => el('details', { id }, el('summary', { textContent: summary }), el('pre', { textContent: text }));

/** A button asking main to open one of ABOUT_LINKS. */
const opener = (label: string, link: AboutLink, id: string): HTMLButtonElement => {
  const b = el('button', { type: 'button', textContent: label, id });
  b.addEventListener('click', () => bridge.open(link));
  return b;
};

function show(info: AboutInfo): void {
  $('name').textContent = info.name;
  $('tagline').textContent = A.tagline;
  $('version').textContent = A.version(info.version, info.build);
  $('copyright').textContent = A.copyright;
  const head = (text: string): HTMLHeadingElement => el('h2', { textContent: text });
  $('sections').replaceChildren(
    el('section', { id: 'license' }, head(A.licenseTitle), el('p', { textContent: A.licenseLine }), long(A.licenseShow, info.license, 'license-text')),
    el('section', { id: 'game' }, head(A.gameTitle), el('p', { textContent: A.creditsGame }), el('p', { textContent: A.noticeLine }), long(A.noticeShow, info.notice, 'notice-text')),
    el('section', { id: 'openshores' }, head(A.openShoresTitle), el('p', { textContent: A.creditsOpenShores })),
    el(
      'section',
      { id: 'third-party' },
      head(A.otherTitle),
      el('p', { textContent: A.otherLine }),
      long(A.thirdPartyShow, info.thirdParty, 'third-party-text'),
      el('div', { className: 'row' }, opener(A.openChromium, 'chromiumLicenses', 'open-chromium')),
    ),
  );
  document.body.dataset.state = 'ready';
}

$('unofficial').textContent = A.unofficial;
$('close').textContent = A.close;
$('close').addEventListener('click', () => bridge.close());
// Esc closes the window, as a dialog's would.
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') bridge.close();
});
void bridge.info().then(show);
// Null while the app has no updater: the line stays empty.
void bridge.update().then((s) => {
  if (s === null) return;
  const draw = (now: UpdateStatus): void => drawUpdate($('update'), now, (c) => bridge.updateCall(c));
  bridge.onUpdate(draw);
  draw(s);
});
