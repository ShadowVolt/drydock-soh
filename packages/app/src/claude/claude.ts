// SPDX-License-Identifier: MIT
// The Claude pane's page (claude.html): a head with its name and buttons, whose upper edge is the drag bar, and under it
// a terminal (xterm.js) or, when none runs, a few sentences. Main has the process; this page draws and types.
//
// Keys. While the terminal has them, all go to Claude but main's (menu.ts PANE_KEYS) and: F6 back to the ship, Shift+F6
// to the pane's own buttons (Esc goes back from there), Shift+Enter a new line, and the ones that copy and paste. The
// head says who has the keys, in words and by its color.
//
// Links. A link's text is whatever was printed, so main says what it would open, and that is shown whole at the foot of
// the pane while the pointer is on it. A click shows the same with a button; only the button opens it, or Ctrl+click
// once the target has been shown.
//
// Nothing printed is ever put in the page as HTML, or logged.
import '@xterm/xterm/css/xterm.css';
import { FitAddon } from '@xterm/addon-fit';
import { Terminal, type ITheme } from '@xterm/xterm';
import type { AiProvider, ClaudePaneBridge, ClaudePaneState, PaneTarget } from '../shared/claude-pane';
import { TEXT } from '../shared/text';
import { cleanPaste, guardTerminal } from './guard';
import { linkProvider } from './links';

declare global {
  interface Window {
    drydockClaude: ClaudePaneBridge;
  }
}

const bridge = window.drydockClaude;
const T = TEXT.claudePane;
const A = TEXT.aiAssistant;

let provider: AiProvider = 'claude';
let currentState: ClaudePaneState = { is: 'intro' };

function providerCopy() {
  if (provider === 'antigravity') {
    return {
      title: A.antigravity,
      terminal: A.agyTerminal,
      keysHere: A.agyKeysHere,
      keysAway: A.agyKeysAway,
      hideTip: A.agyHideTip,
      endTip: A.agyEndTip,
      introTitle: A.agyIntroTitle,
      intro: A.agyIntro,
      introNote: A.agyIntroNote,
      start: A.agyStart,
      starting: A.agyStarting,
      missingTitle: A.agyMissingTitle,
      missing: A.agyMissing,
      ended: A.agyEnded,
      endedCode: A.agyEndedCode,
      failedTitle: A.agyFailedTitle,
      failedOther: A.agyFailedOther,
    };
  }
  return {
    title: T.title,
    terminal: T.terminal,
    keysHere: T.keysHere,
    keysAway: T.keysAway,
    hideTip: T.hideTip,
    endTip: T.endTip,
    introTitle: T.introTitle,
    intro: T.intro,
    introNote: T.introNote,
    start: T.start,
    starting: T.starting,
    missingTitle: T.missingTitle,
    missing: T.missing,
    ended: T.ended,
    endedCode: T.endedCode,
    failedTitle: T.failedTitle,
    failedOther: T.failedOther,
  };
}

const $ = (id: string): HTMLElement => document.getElementById(id)!;
const el = <K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...kids: (Node | string)[]): HTMLElementTagNameMap[K] => {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids);
  return e;
};
const button = (label: string, go: () => void, props: Partial<HTMLButtonElement> = {}): HTMLButtonElement => {
  const b = el('button', { type: 'button', textContent: label, ...props });
  b.addEventListener('click', go);
  return b;
};

// ---------------------------------------------------------------- the terminal

/** The terminal's colors: the page's tokens. In high contrast the page's tokens are the system's own colors (claude.html), light or dark. */
function theme(): ITheme {
  const probe = el('span');
  document.body.append(probe);
  // Through a real element: a token may name another, or one of the system's colors, and xterm.js wants plain ones.
  const color = (token: string): string => {
    probe.style.color = `var(${token})`;
    return getComputedStyle(probe).color;
  };
  const t: ITheme = {
    background: color('--bg-app'),
    foreground: color('--text'),
    cursor: color('--accent'),
    cursorAccent: color('--bg-app'),
    selectionBackground: color('--line-strong'),
    selectionInactiveBackground: color('--line'),
    scrollbarSliderBackground: color('--line'),
    scrollbarSliderHoverBackground: color('--line-strong'),
    scrollbarSliderActiveBackground: color('--line-strong'),
  };
  probe.remove();
  return t;
}

const highContrast = window.matchMedia('(forced-colors: active)');
/** Whatever colors Claude's own theme has (a light one on our dark ground, too), its text stays readable; in high contrast more so. */
const contrast = (): number => (highContrast.matches ? 7 : 4.5);

const term = new Terminal({
  theme: theme(),
  minimumContrastRatio: contrast(),
  fontFamily: "'Cascadia Mono', Consolas, 'DejaVu Sans Mono', 'Liberation Mono', monospace",
  fontSize: 13,
  scrollback: 5000,
  cursorBlink: false,
  // Off by default too; written down since it matters: no report of the window goes back.
  windowOptions: {},
  // Its errors would hold what was printed, and the app's log takes a page's errors.
  logLevel: 'off',
  linkHandler: {
    // Main judges every kind, and says so when it opens none.
    allowNonHttpProtocols: true,
    hover: (_e, text) => hover(text),
    leave: () => unhover(),
    activate: (e, text) => activate(e, text),
  },
});
const fit = new FitAddon();
term.loadAddon(fit);
guardTerminal(term);
term.open($('terminal'));
term.textarea?.setAttribute('aria-label', T.terminal);

/** True while the end of an earlier output is drawn again: what the terminal answers to it was answered long ago. */
let replaying = false;
let running = false;

term.onData((data) => {
  if (running && !replaying) bridge.input(data);
});
term.onBell(() => {
  if (!replaying) bridge.bell();
});

function fitNow(): void {
  const s = fit.proposeDimensions();
  if (!s || !Number.isFinite(s.cols) || !Number.isFinite(s.rows)) return;
  const cols = Math.max(2, s.cols);
  const rows = Math.max(1, s.rows);
  if (cols !== term.cols || rows !== term.rows) term.resize(cols, rows);
  bridge.size(cols, rows);
}
// At most once a frame: a drag of the edge or the window sends many sizes, and Claude draws itself anew at each.
let fitting = 0;
new ResizeObserver(() => {
  if (fitting === 0)
    fitting = requestAnimationFrame(() => {
      fitting = 0;
      fitNow();
    });
}).observe($('terminal'));

highContrast.addEventListener('change', () => {
  term.options.theme = theme();
  term.options.minimumContrastRatio = contrast();
});

// ---------------------------------------------------------------- keys, copy and paste

/** Whether the pane has the keys, in the head's words and color. */
function showKeys(): void {
  const c = providerCopy();
  const here = document.hasFocus();
  document.body.dataset.keys = here ? 'here' : 'away';
  $('keys').textContent = here ? (running ? c.keysHere : T.keysIdle) : c.keysAway;
}
window.addEventListener('focus', () => {
  showKeys();
  // The window gives the keys to the page, not to a part of it.
  if (document.activeElement === null || document.activeElement === document.body) focusMain();
});
window.addEventListener('blur', showKeys);

/** The keys go to the terminal, or to the first button of what is shown instead. */
function focusMain(): void {
  const b = $('words').hidden ? null : $('words').querySelector('button');
  if (b) b.focus();
  else term.focus();
}

// Before the terminal and before any button.
window.addEventListener(
  'keydown',
  (e) => {
    const plain = !e.ctrlKey && !e.altKey && !e.metaKey;
    const inTerminal = document.activeElement === term.textarea;
    let mine = true;
    if (e.key === 'F6' && plain && !e.shiftKey) bridge.toShip();
    else if (e.key === 'F6' && plain) (document.querySelector<HTMLButtonElement>('#link:not([hidden]) button, #words:not([hidden]) button') ?? $('hide')).focus();
    else if (e.key === 'Escape' && plain && !inTerminal) {
      closeLink();
      focusMain();
    } else mine = false;
    if (!mine) return;
    e.preventDefault();
    e.stopPropagation();
  },
  true,
);

/** The terminal's own keys: false leaves the key to the browser, which copies and pastes with it. */
term.attachCustomKeyEventHandler((e) => {
  const ctrl = e.ctrlKey && !e.altKey && !e.metaKey;
  // As /terminal-setup of Claude Code teaches VS Code: ESC and Enter are a new line.
  if (e.key === 'Enter' && e.shiftKey && !e.ctrlKey && !e.altKey && !e.metaKey) {
    if (e.type === 'keydown') term.input('\x1b\r', true);
    e.preventDefault();
    return false;
  }
  // By the letter, or by the key's place where the layout has no Latin letters.
  const is = (letter: string): boolean => e.key.toLowerCase() === letter || (e.code === `Key${letter.toUpperCase()}` && !/^[a-z]$/i.test(e.key));
  if ((ctrl && is('c') && (e.shiftKey || term.hasSelection())) || (ctrl && !e.shiftKey && e.key === 'Insert')) {
    if (e.type === 'keydown') {
      e.preventDefault();
      copy();
    }
    return false;
  }
  if (ctrl && is('v')) return false;
  if (e.shiftKey && !e.ctrlKey && !e.altKey && e.key === 'Insert') return false;
  return true;
});

/** Copies what is marked; xterm.js fills the copy event. The mark goes, so that the next Ctrl+C reaches Claude. */
function copy(): void {
  const box = term.textarea;
  if (!term.hasSelection() || !box) return;
  // The browser copies only where something is marked in the page's own way, as xterm.js does it for the right button.
  box.value = term.getSelection();
  box.select();
  document.execCommand('copy');
  box.value = '';
  term.clearSelection();
}

// Every paste, by key, by menu or by the middle button, goes through cleanPaste, before xterm.js sees it.
window.addEventListener(
  'paste',
  (e) => {
    e.preventDefault();
    e.stopPropagation();
    const text = cleanPaste(e.clipboardData?.getData('text/plain') ?? '', term.modes.bracketedPasteMode);
    if (running && text !== '') term.paste(text);
  },
  true,
);

// A file or a link dropped here goes nowhere: the page must not load it.
for (const type of ['dragover', 'drop'] as const) window.addEventListener(type, (e) => e.preventDefault());

// ---------------------------------------------------------------- links

/** The link under the pointer, once its target is shown; a click's, while its button waits. */
let over: { text: string; shown: boolean } | null = null;
let asked: string | null = null;

function showLink(text: string, t: PaneTarget | null, buttons: boolean): void {
  const what = el('span', { className: 'what', textContent: t ? T.opens[t.what] : T.opensNothing });
  // The target by itself, whole, left to right whatever its letters are.
  const target = el('bdi', { className: 'target', dir: 'ltr', textContent: t ? t.target : text });
  const line = el('div', { className: 'line' }, what, ' ', target);
  if (t && buttons) {
    const go = (): void => {
      bridge.open(text);
      closeLink();
      term.focus();
    };
    const no = (): void => {
      closeLink();
      term.focus();
    };
    $('link').replaceChildren(line, el('div', { className: 'row' }, button(t.what === 'show' ? T.openFolder : T.open, go), button(T.cancel, no)));
  } else $('link').replaceChildren(line, ...(t ? [el('div', { className: 'how', textContent: T.linkHow })] : []));
  $('link').hidden = false;
}

function closeLink(): void {
  asked = null;
  $('link').hidden = true;
  $('link').replaceChildren();
}

function hover(text: string): void {
  const mine = { text, shown: false };
  over = mine;
  void bridge.target(text).then((t) => {
    // Gone meanwhile, or a click's button waits there.
    if (over !== mine || asked !== null) return;
    showLink(text, t, false);
    // Counted as shown once it has been drawn.
    if (t) requestAnimationFrame(() => requestAnimationFrame(() => (mine.shown = true)));
  });
}

function unhover(): void {
  over = null;
  if (asked === null) closeLink();
}

function activate(e: MouseEvent, text: string): void {
  if (e.button !== 0) return;
  if ((e.ctrlKey || e.metaKey) && over?.text === text && over.shown) return bridge.open(text);
  asked = text;
  void bridge.target(text).then((t) => {
    if (asked !== text) return;
    if (t === null) asked = null;
    showLink(text, t, true);
  });
}

term.registerLinkProvider(linkProvider(term, { target: (text) => bridge.target(text), hover, leave: unhover, activate }));

// ---------------------------------------------------------------- the head and the words

const height = (px: number, done: boolean): void => bridge.height(px, done);
const edge = $('edge');
edge.setAttribute('aria-label', T.resize);
edge.addEventListener('pointerdown', (e) => {
  if (e.button !== 0) return;
  e.preventDefault();
  edge.setPointerCapture(e.pointerId);
  // By the screen: the page moves under the pointer as it grows.
  const from = { y: e.screenY, height: window.innerHeight };
  const px = (m: PointerEvent): number => from.height + from.y - m.screenY;
  const move = (m: PointerEvent): void => height(px(m), false);
  const end = (m: PointerEvent): void => {
    edge.removeEventListener('pointermove', move);
    edge.removeEventListener('pointerup', end);
    edge.removeEventListener('pointercancel', end);
    height(px(m), true);
  };
  edge.addEventListener('pointermove', move);
  edge.addEventListener('pointerup', end);
  edge.addEventListener('pointercancel', end);
});
edge.addEventListener('keydown', (e) => {
  const by = e.key === 'ArrowUp' ? 20 : e.key === 'ArrowDown' ? -20 : 0;
  if (by === 0) return;
  e.preventDefault();
  height(window.innerHeight + by, true);
});

const pickClaude = $('pick-claude') as HTMLButtonElement;
const pickAntigravity = $('pick-antigravity') as HTMLButtonElement;
$('provider-switch').setAttribute('aria-label', A.sectionTitle);
pickClaude.textContent = A.claude;
pickAntigravity.textContent = A.antigravity;
pickClaude.addEventListener('click', () => {
  if (provider !== 'claude') bridge.setProvider?.('claude');
});
pickAntigravity.addEventListener('click', () => {
  if (provider !== 'antigravity') bridge.setProvider?.('antigravity');
});

const endButton = button(T.end, () => bridge.end(), { title: providerCopy().endTip });
const hideButton = button(T.hide, () => bridge.hide(), { id: 'hide', title: providerCopy().hideTip });
$('head').append(endButton, hideButton);

function applyProviderUi(): void {
  const c = providerCopy();
  $('name').textContent = c.title;
  term.textarea?.setAttribute('aria-label', c.terminal);
  endButton.title = c.endTip;
  hideButton.title = c.hideTip;
  pickClaude.setAttribute('aria-pressed', String(provider === 'claude'));
  pickAntigravity.setAttribute('aria-pressed', String(provider === 'antigravity'));
  showKeys();
}
applyProviderUi();
// A click on the head's empty part gives the keys to the terminal, as one on the terminal does.
$('head').addEventListener('click', (e) => {
  if (!(e.target instanceof HTMLButtonElement)) focusMain();
});

const paragraphs = (lines: readonly string[]): HTMLElement[] => lines.map((l) => el('p', { textContent: l }));

/** What the page says while no assistant runs; null while one does. */
function wordsFor(s: ClaudePaneState): HTMLElement[] | null {
  const c = providerCopy();
  const heading = (text: string): HTMLElement => el('h1', { textContent: text });
  const row = (...b: HTMLElement[]): HTMLElement => el('div', { className: 'row' }, ...b);
  const again = (label: string): HTMLButtonElement => button(label, () => bridge.start());
  switch (s.is) {
    case 'intro':
      return [heading(c.introTitle), ...paragraphs(c.intro), el('p', { className: 'dim', textContent: c.introNote }), row(again(c.start), button(T.hide, () => bridge.hide()))];
    case 'starting':
      return [el('p', { textContent: c.starting })];
    case 'missing':
      return [heading(c.missingTitle), ...paragraphs(c.missing), row(button(T.install, () => bridge.install()), again(T.lookAgain))];
    case 'failed':
      return [heading(c.failedTitle), el('p', { className: 'reason', textContent: T.failed(s.why) }), el('p', { textContent: c.failedOther }), row(again(T.startAgain))];
    case 'ended':
      return [el('p', { textContent: s.code === null || s.code === 0 ? c.ended : c.endedCode(s.code) }), row(again(T.startAgain))];
    case 'running':
      return null;
  }
}

function renderState(s: ClaudePaneState): void {
  const words = $('words');
  const inWords = words.contains(document.activeElement);
  currentState = s;
  running = s.is === 'running';
  const show = wordsFor(s);
  words.replaceChildren(...(show ?? []));
  words.hidden = show === null;
  // After its end the terminal stays readable, with the words at its foot; before a start they have the whole pane.
  words.dataset.over = s.is === 'ended' ? 'foot' : 'all';
  endButton.hidden = !running;
  showKeys();
  if (document.hasFocus() && (inWords || document.activeElement === document.body || document.activeElement === null || !running)) focusMain();
}

let now: ClaudePaneState['is'] | null = null;
bridge.onState((s) => {
  if (s.is === 'starting' && now !== null) {
    // What an earlier one printed goes, with every mode it left on.
    term.reset();
    term.clear();
    closeLink();
  }
  now = s.is;
  renderState(s);
});

bridge.onOutput((data) => term.write(data, () => bridge.drawn(data.length)));
bridge.onReplay((data) => {
  replaying = true;
  term.reset();
  term.write(data, () => {
    replaying = false;
  });
});
bridge.onLook((l) => {
  term.options.screenReaderMode = l.screenReader;
  if (l.windowsBuild !== null) term.options.windowsPty = { backend: 'conpty', buildNumber: l.windowsBuild };
  if (l.provider && l.provider !== provider) {
    provider = l.provider;
    term.reset();
    term.clear();
    closeLink();
    applyProviderUi();
    renderState(currentState);
  }
});

showKeys();
fitNow();
