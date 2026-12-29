// SPDX-License-Identifier: MIT
// The design tab strip over each window's tabs (shell.html): one tab a design, the shown one marked, a dot on an
// unsaved one where its close button sits until the pointer is over it, and "+" at the end. Under it, in a window with
// no tab, the start page: the logo, New Design, Open and the sample ship, the guide, the keys and Claude; beside them
// the settings to set once (first run) or the recent files; above, the copies kept of designs never saved. A click shows a tab, a
// middle click or its close button closes it, a drag along the strip moves it, and "+" opens a design. Main pushes
// the state (window.drydockShell.onStrip) and does every call; whenever this page takes the focus (a strip call or any
// other click on it) main gives the keys back to the shown tab, so this page never keeps them while there is one; with
// no tab it holds them, and main takes New, Open and Preferences from it. No key is handled here: main takes the keys
// (keyForMain, emptyWindowKey).
//
// Prior art: VS Code's and browsers' tab strips (click, middle click, drag to reorder, the unsaved dot in place of the
// close button until hover, the full path in the tooltip); VS Code's empty window (New and Open in the window that has
// no editor).
import { closeTip, dropIndex, sameDay, type EmptyPane, type KeptCopy, type RecentFile, type ShellBridge, type StripState } from '../shared/tab-strip';
import { icon } from '../renderer/icons';
import { TEXT } from '../shared/text';
import { updateNote } from './update-note';
import type { WelcomeCall, WelcomeState } from '../shared/report';
import type { ModsBridge } from '../preload/mods-bridge';
import { ModsManagerDialog } from '../renderer/mods/mods-manager-dialog';

declare global {
  interface Window {
    drydockShell: ShellBridge;
    drydockMods?: ModsBridge;
  }
}

const bridge = window.drydockShell;
let modsSummaryText: string = TEXT.empty.modsHint;
const modsDialog = new ModsManagerDialog(undefined, () => void refreshModsSummary(), {
  onReloaded: () => void refreshModsSummary(),
});
window.drydockMods?.onOpen?.(() => modsDialog.open());

async function refreshModsSummary(): Promise<void> {
  const modsBridge = window.drydockMods;
  if (!modsBridge) return;
  try {
    const status = await modsBridge.status();
    const total = status.installed.length;
    const enabled = status.installed.filter((m) => m.enabled).length;
    modsSummaryText = total > 0 ? TEXT.empty.modsSummary(enabled, total) : TEXT.empty.modsHint;
  } catch {
    modsSummaryText = TEXT.empty.modsHint;
  }
  const summaryEl = document.getElementById('empty-mods-summary');
  if (summaryEl) summaryEl.textContent = modsSummaryText;
}
const strip = document.getElementById('strip')!;
const empty = document.getElementById('empty')!;
const brand = document.getElementById('brand')!;
const startBody = document.getElementById('start')!;
/** The drag's data type: only a tab of this strip drops here. */
const DRAG_TYPE = 'application/x-drydock-tab';

let state: StripState = { tabs: [], active: null, empty: null, tips: { add: '', close: '', closeOther: '', unsaved: '', waiting: '', newDesign: '', open: '' } };
/** The tab being dragged, by id; null with no drag. */
let dragged: number | null = null;

/** Where a drop over `el` puts the dragged tab: the tab under the pointer and which half of it. */
function dropAt(e: DragEvent, el: HTMLElement | null): { over: number; after: boolean } {
  const tab = el?.closest<HTMLElement>('.tab');
  if (!tab) return { over: state.tabs.length - 1, after: true }; // past the last tab: the end
  const r = tab.getBoundingClientRect();
  return { over: state.tabs.findIndex((t) => String(t.id) === tab.dataset.id), after: e.clientX > r.left + r.width / 2 };
}

function clearMarks(): void {
  for (const el of strip.querySelectorAll('.drop-before, .drop-after')) el.classList.remove('drop-before', 'drop-after');
}

function draw(s: StripState): void {
  state = s;
  const els = s.tabs.map((t) => {
    const el = document.createElement('div');
    el.className = 'tab';
    el.setAttribute('role', 'tab');
    el.setAttribute('aria-selected', String(t.id === s.active));
    el.classList.toggle('on', t.id === s.active);
    el.classList.toggle('dirty', t.dirty);
    el.dataset.id = String(t.id);
    el.draggable = true;
    // The unsaved state is said in the tooltip: the dot itself gives way to the close button under the pointer.
    el.title = TEXT.tabs.tabTip(t.path ?? t.name, t.dirty ? s.tips.unsaved : null);
    if (t.waiting) {
      const wait = document.createElement('span');
      wait.className = 'wait';
      wait.title = s.tips.waiting;
      el.append(wait);
    }
    const name = document.createElement('span');
    name.className = 'name';
    name.textContent = t.name;
    const close = document.createElement('button');
    close.className = 'close';
    close.tabIndex = -1;
    close.title = closeTip(s.tips, t.id === s.active);
    close.setAttribute('aria-label', close.title);
    const dot = document.createElement('span');
    dot.className = 'dot';
    close.append(icon('x'), dot);
    close.addEventListener('click', (e) => {
      e.stopPropagation();
      bridge.close(t.id);
    });
    el.append(name, close);
    el.addEventListener('click', () => bridge.activate(t.id));
    // A middle click closes, as in a browser; its press would start the system's scrolling otherwise.
    el.addEventListener('mousedown', (e) => {
      if (e.button === 1) e.preventDefault();
    });
    el.addEventListener('auxclick', (e) => {
      if (e.button !== 1) return;
      e.preventDefault();
      bridge.close(t.id);
    });
    el.addEventListener('dragstart', (e) => {
      dragged = t.id;
      e.dataTransfer?.setData(DRAG_TYPE, String(t.id));
      if (e.dataTransfer) e.dataTransfer.effectAllowed = 'move';
    });
    el.addEventListener('dragend', () => {
      dragged = null;
      clearMarks();
    });
    return el;
  });
  const add = document.createElement('button');
  add.id = 'new-tab';
  add.tabIndex = -1;
  add.title = s.tips.add;
  add.setAttribute('aria-label', s.tips.add);
  add.append(icon('plus'));
  add.addEventListener('click', () => bridge.add());
  strip.replaceChildren(...els, add, ...(s.update ? [updateNote(s.update, (c) => bridge.update(c))] : []));
  empty.style.bottom = `${s.pane ?? 0}px`;
  drawEmpty(s);
}

function element<K extends keyof HTMLElementTagNameMap>(tag: K, id: string, text?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (id !== '') e.id = id;
  if (text !== undefined) e.textContent = text;
  return e;
}

/** A button of the start page. Its id is how the keyboard focus finds it again after a redraw. */
function button(id: string, className: string, label: string, go: () => void, tip?: string): HTMLButtonElement {
  const b = element('button', id, label);
  b.type = 'button';
  b.className = className;
  if (tip !== undefined) b.title = tip;
  b.addEventListener('click', go);
  return b;
}

/** A section under its heading. */
function section(id: string, heading: string, ...body: HTMLElement[]): HTMLElement {
  const box = element('section', id);
  box.append(element('h2', '', heading), ...body);
  return box;
}

/**
 * The recent files: one button each, the design's name with its folder dimmed after it and its path as the tooltip (the
 * home folder as ~). A click names the file; main checks it.
 */
function recentList(files: readonly RecentFile[]): HTMLElement {
  const list = element('ul', '');
  files.forEach((f, i) => {
    const b = button(`recent-${i}`, 'recent', '', () => bridge.openRecent(f.path), f.tip);
    const name = element('span', '', f.name);
    name.className = 'recent-name';
    const folder = element('span', '', f.folder);
    folder.className = 'recent-folder';
    b.append(name, folder);
    const item = element('li', '');
    item.append(b);
    list.append(item);
  });
  return section('empty-recent', TEXT.empty.recentTitle, list);
}

/** The copies kept of designs never saved, each with Open and Discard. */
function keptList(copies: readonly KeptCopy[]): HTMLElement {
  const list = element('ul', '');
  const now = Date.now();
  copies.forEach((c, i) => {
    const at = c.savedAt === null ? null : new Date(c.savedAt);
    const time = at?.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    const when = at === null ? null : sameDay(at.getTime(), now) ? TEXT.empty.today(time!) : `${at.toLocaleDateString()} ${time}`;
    const row = TEXT.empty.keptRow(c.name, when);
    const name = element('span', '', row);
    name.className = 'kept-name';
    name.title = c.file;
    const open = button(`kept-open-${i}`, 'small', TEXT.empty.keptOpen, () => bridge.openKept(c.file, c.place));
    open.setAttribute('aria-label', TEXT.empty.keptOpenOf(row));
    const discard = button(`kept-discard-${i}`, 'small', TEXT.empty.keptDiscard, () => bridge.discardKept(c.file, c.place));
    discard.setAttribute('aria-label', TEXT.empty.keptDiscardOf(row));
    const item = element('li', '');
    item.append(name, open, discard);
    list.append(item);
  });
  return section('empty-kept', TEXT.empty.keptTitle, list);
}

/** A checkbox with its words. */
function check(id: string, words: string, on: boolean, set: (on: boolean) => void): HTMLLabelElement {
  const label = element('label', '');
  const box = element('input', id);
  box.type = 'checkbox';
  box.checked = on;
  box.addEventListener('change', () => set(box.checked));
  label.append(box, words);
  return label;
}

function fieldset(legend: string, ...body: HTMLElement[]): HTMLFieldSetElement {
  const box = element('fieldset', '');
  box.append(element('legend', '', legend), ...body);
  return box;
}

/** One of a few, as radio buttons on a line under `heading`. */
function choice<T extends string>(name: string, heading: string, choices: Readonly<Record<T, string>>, now: T, choose: (v: T) => void): HTMLElement {
  const labels = (Object.entries(choices) as [T, string][]).map(([value, words]) => {
    const label = element('label', '');
    const r = element('input', `${name}-${value}`);
    r.type = 'radio';
    r.name = name;
    r.checked = now === value;
    r.addEventListener('change', () => choose(value));
    label.append(r, words);
    return label;
  });
  return fieldset(heading, ...labels);
}

/** The few settings of the first run. Nothing has to be answered. */
function settingsOnce(w: WelcomeState): HTMLElement {
  const set = (patch: Omit<Extract<WelcomeCall, { do: 'set' }>, 'do'>): void => bridge.welcome({ do: 'set', ...patch });
  const parts: HTMLElement[] = [
    choice('welcome-units', TEXT.prefs.sections.units, { m: TEXT.units.metres, ft: TEXT.units.feet }, w.units, (units) => set({ units })),
    choice('welcome-keys', TEXT.prefs.previewKeys, TEXT.prefs.previewKeySets, w.previewKeys, (previewKeys) => set({ previewKeys })),
    fieldset(TEXT.empty.mouse, check('welcome-emulate', TEXT.prefs.emulate, w.emulate3Button, (emulate3Button) => set({ emulate3Button }))),
  ];
  // What GitHub sees stands under the box, before the first question is asked (main/update.ts FIRST_LOOK).
  if (w.checkForUpdates !== undefined) {
    const note = element('p', 'welcome-updates-note', TEXT.empty.updatesNote);
    const box = check('welcome-updates', TEXT.prefs.checkForUpdates, w.checkForUpdates, (checkForUpdates) => set({ checkForUpdates }));
    box.querySelector('input')!.setAttribute('aria-describedby', note.id);
    parts.push(fieldset(TEXT.empty.updates, box, note));
  }
  return section('empty-settings', TEXT.empty.settingsTitle, ...parts);
}

/** The start page's left column: what to do. */
function startActions(s: StripState, pane: EmptyPane): HTMLElement {
  const box = element('div', 'empty-actions');
  const modsCard = element('section', 'empty-mods-card');
  const modsTitle = element('h2', '', TEXT.empty.modsTitle);
  const modsSummary = element('p', 'empty-mods-summary', modsSummaryText);
  modsSummary.className = 'mods-card-summary';
  const modsBtn = button('empty-mods', 'start', TEXT.empty.modsOpen, () => modsDialog.open());
  modsCard.append(modsTitle, modsSummary, modsBtn);
  box.append(
    button('empty-new', 'start main', TEXT.empty.newDesign, () => bridge.newDesign(), s.tips.newDesign),
    button('empty-open', 'start', TEXT.empty.open, () => bridge.open(), s.tips.open),
    ...(pane.sample ? [button('empty-sample', 'start', TEXT.empty.sample, () => bridge.openSample())] : []),
    modsCard,
    button('empty-guide', 'link', TEXT.empty.guide, () => bridge.welcome({ do: 'guide' })),
    button('empty-keys', 'link', TEXT.empty.keys, () => bridge.welcome({ do: 'preferences' }), TEXT.welcome.mouse),
    button('empty-claude', 'link', TEXT.empty.claude, () => bridge.welcome({ do: 'claude' })),
  );
  return box;
}

/** The start page: shown when the window has no tab, hidden otherwise. */
function drawEmpty(s: StripState): void {
  const wasHidden = empty.hidden;
  empty.hidden = s.empty === null;
  if (s.empty === null) {
    brandVersion.hidden = true;
    startBody.replaceChildren();
    return;
  }
  if (s.empty.version) {
    brandVersion.textContent = TEXT.updates.versionLine(s.empty.version);
    brandVersion.hidden = false;
  } else {
    brandVersion.textContent = '';
    brandVersion.hidden = true;
  }
  // Main sends the state again after any change: the control with the keyboard's focus keeps it.
  const held = document.activeElement instanceof HTMLElement && startBody.contains(document.activeElement) ? document.activeElement.id : null;
  const right = element('div', 'empty-side');
  if (s.empty.welcome) right.append(settingsOnce(s.empty.welcome));
  else if (s.empty.recent.length > 0) right.append(recentList(s.empty.recent));
  const columns = element('div', 'empty-columns');
  columns.append(startActions(s, s.empty), right);
  const parts: HTMLElement[] = [];
  if (s.empty.kept) parts.push(keptList(s.empty.kept));
  parts.push(columns);
  if (s.empty.notice !== null) parts.push(element('p', 'empty-notice', s.empty.notice));
  startBody.replaceChildren(...parts);
  // The start of the keyboard's way is New Design, and again when a redraw took the focused row away.
  if (held !== null) (document.getElementById(held) ?? document.getElementById('empty-new'))?.focus();
  else if (wasHidden || document.activeElement === document.body) document.getElementById('empty-new')?.focus();
  if (wasHidden) void refreshModsSummary();
}

const brandVersion = element('p', '', '');
brandVersion.className = 'brand-version';
brandVersion.hidden = true;
{
  const words = element('div', '');
  words.append(element('h1', '', TEXT.app.name), element('p', '', TEXT.empty.tagline), brandVersion);
  brand.append(words);
}

// A drag moves a tab within this strip only: anything else dragged over it is refused.
strip.addEventListener('dragover', (e) => {
  if (dragged === null || !e.dataTransfer?.types.includes(DRAG_TYPE)) return;
  e.preventDefault();
  e.dataTransfer.dropEffect = 'move';
  clearMarks();
  const { over, after } = dropAt(e, e.target as HTMLElement | null);
  strip.querySelectorAll<HTMLElement>('.tab')[over]?.classList.add(after ? 'drop-after' : 'drop-before');
});
strip.addEventListener('dragleave', (e) => {
  if (!strip.contains(e.relatedTarget as Node | null)) clearMarks();
});
strip.addEventListener('drop', (e) => {
  if (dragged === null || !e.dataTransfer?.types.includes(DRAG_TYPE)) return;
  e.preventDefault();
  const from = state.tabs.findIndex((t) => t.id === dragged);
  const { over, after } = dropAt(e, e.target as HTMLElement | null);
  const id = dragged;
  dragged = null;
  clearMarks();
  if (from < 0 || over < 0) return;
  const to = dropIndex(from, over, after);
  if (to !== from) bridge.move(id, to);
});

bridge.onStrip(draw);
