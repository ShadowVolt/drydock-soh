// SPDX-License-Identifier: MIT
// The Preferences page: View (the display a new window starts in), Input (the keymap editor and Emulate 3-button
// mouse), Files, Claude, Units, Grid and snap, and Rooms. Each change goes
// to main at once through window.drydockPrefs, and every window follows it; a change made elsewhere (a design window,
// the Settings menu) shows here as it comes. The keymap's model is keymap-editor.ts; this file is its DOM.
//
// Prior art: Blender's Preferences window (sections down the left, Input › Emulate 3 Button Mouse, Keymap with a
// search, a press-a-key capture field, reset per item and for the whole keymap).
import '../shared/composing';
import { DEFAULT_SETTINGS, EYE_LIMITS_FT, type PrefsBridge, type Settings, type SettingsPatch, type Units } from '../shared/ipc';
import { actionFor, chordText, ctrlHeld, KEYMAP, keymapOf, settingsKeymap, shownOf, type ActionId, type Binding, type Chord, type KeyContext } from '../shared/keys';
import { TEXT } from '../shared/text';
import { icon } from '../renderer/icons';
import { GRID_LIMITS_FT, gridSnapOf, shownLimit } from '../shared/grid-snap';
import { parseLength, toDisplay } from '../renderer/units';
import { isClick } from '../renderer/view/navigation';
import { asRowGesture, cautionText, chordFromKey, chordFromPointer, chordFromWheel, clashText, editorRows, refusal, resetAll, resetOne, setChord, type EditorRow } from './keymap-editor';
import { selectsNumbers } from '../renderer/number-click';

declare global {
  interface Window {
    drydockPrefs: PrefsBridge;
  }
}

/** Whether Preview draws the game's planets, set by the build (vite-core.ts planetSwitch). */
declare const __DRYDOCK_PLANET__: boolean;

const bridge = window.drydockPrefs;
const MAC = /Mac/.test(navigator.platform);

type Section = 'view' | 'input' | 'files' | 'claude' | 'units' | 'grid' | 'rooms' | 'updates';
/** Updates joins at the start, where this build has an address to ask. */
const SECTIONS: Section[] = ['view', 'input', 'files', 'claude', 'units', 'grid', 'rooms'];

/** The settings main sent last; the page shows these and edits from them. */
let settings: Settings = DEFAULT_SETTINGS;
let section: Section = 'input';
let filter = '';
/** The row and chord taking the next press, with what it said about a press it wouldn't take. */
let capture: { action: ActionId; context: KeyContext; index: number; row: EditorRow; said: string | null } | null = null;
/** A mouse press over the capture field, until it is let go: a click, or a drag once it moves 3 px. */
let press: { button: number; at: [number, number]; dragged: boolean; e: PointerEvent } | null = null;
let askingResetAll = false;

const $ = (id: string): HTMLElement => document.getElementById(id)!;
const el = <K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...kids: (Node | string)[]): HTMLElementTagNameMap[K] => {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids);
  return e;
};

const keymapNow = (): readonly Binding[] => settingsKeymap(settings);
/** The defaults now, by the set of keys chosen for Preview. */
const defaultsNow = (): readonly Binding[] => keymapOf(settings.previewKeys);

/** Says what went wrong at the foot of the window (main refused or couldn't save a change). */
function say(text: string): void {
  const s = $('status');
  if (text === '') s.replaceChildren();
  else s.replaceChildren(el('span', { className: 'glyph' }), el('span', {}, text));
}

/** Sends a change to main; the settings that come back are shown. A refusal is said, and the page shows what is saved. */
function save(patch: SettingsPatch): void {
  void bridge.update(patch).then(
    (s) => {
      say('');
      show(s);
    },
    (e: unknown) => {
      say(TEXT.prefs.notSaved(e instanceof Error ? e.message.replace(/^Error invoking remote method '[^']*': (?:Error: )?/, '') : String(e)));
      render();
    },
  );
}

/** Takes new settings: the page redraws what changed. A change while a key is being captured ends the capture. */
function show(s: Settings): void {
  settings = s;
  capture = null;
  press = null;
  render();
}

// ------------------------------------------------------------------------------------------- the sections

/** Cached Antigravity plugin status for the AI Assistant section. */
let agStatus: { installed: boolean; version: string | null; dir: string; stale: boolean } | null = null;
let agStatusLoaded = false;

function refreshAgStatus(): void {
  if (!bridge.antigravityPluginStatus) return;
  agStatusLoaded = true;
  void bridge.antigravityPluginStatus().then(
    (st) => {
      agStatus = st;
      if (section === 'claude') render();
    },
    (e: unknown) => {
      say(TEXT.prefs.notSaved(String(e)));
    },
  );
}

function renderSections(): void {
  const nav = $('sections');
  nav.replaceChildren(
    ...SECTIONS.map((id) => {
      const label = id === 'claude' ? TEXT.aiAssistant.sectionTitle : TEXT.prefs.sections[id];
      const b = el('button', { type: 'button', textContent: label, id: `tab-${id}` });
      b.setAttribute('role', 'tab');
      b.setAttribute('aria-selected', String(id === section));
      b.setAttribute('aria-controls', `section-${id}`);
      b.tabIndex = id === section ? 0 : -1;
      b.dataset.section = id;
      b.addEventListener('click', () => {
        section = id;
        if (id === 'claude') agStatusLoaded = false;
        render();
        $(`tab-${id}`).focus();
      });
      return b;
    }),
  );
}

/** Up and Down move between the sections, as in a vertical tab list. */
function sectionKeys(e: KeyboardEvent): boolean {
  if (!(e.target instanceof HTMLElement) || e.target.getAttribute('role') !== 'tab') return false;
  if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return false;
  const i = SECTIONS.indexOf(section);
  section = SECTIONS[(i + (e.key === 'ArrowDown' ? 1 : SECTIONS.length - 1)) % SECTIONS.length]!;
  render();
  $(`tab-${section}`).focus();
  return true;
}

function render(): void {
  // The element with the focus is found again by its key after the redraw.
  const focusKey = document.activeElement instanceof HTMLElement ? document.activeElement.dataset.focus : undefined;
  renderSections();
  const panel = $('panel');
  const body = section === 'view' ? viewSection() : section === 'input' ? inputSection() : section === 'files' ? filesSection() : section === 'claude' ? claudeSection() : section === 'units' ? unitsSection() : section === 'rooms' ? roomsSection() : section === 'updates' ? updatesSection() : gridSection();
  body.id = `section-${section}`;
  body.setAttribute('role', 'tabpanel');
  body.setAttribute('aria-labelledby', `tab-${section}`);
  panel.replaceChildren(body);
  if (focusKey) document.querySelector<HTMLElement>(`[data-focus="${CSS.escape(focusKey)}"]`)?.focus();
  if (capture) document.querySelector<HTMLElement>('button.capturing')?.focus();
}

// ------------------------------------------------------------------------------------------- View

/**
 * The display a new window starts in: Solid or Wireframe, and X-Ray and Face Orientation on or off; then the camera's
 * rows: zoom to mouse position; the icon parts switch (Drydock's icons, or the game designer's pictures); and Stand
 * here's eye height.
 */
function viewSection(): HTMLElement {
  const sec = el('section', {}, el('h2', {}, TEXT.prefs.sections.view));
  const v = settings.view;
  const group = el('div');
  group.setAttribute('role', 'radiogroup');
  group.setAttribute('aria-label', TEXT.prefs.shading);
  for (const [shading, words] of [['solid', TEXT.prefs.solid], ['game', TEXT.display.asInGame], ['form', TEXT.display.form], ['wireframe', TEXT.display.wireframe]] as const) {
    const r = el('input', { type: 'radio', name: 'shading', value: shading, checked: v.shading === shading, id: `view-${shading}` });
    r.dataset.focus = `view-${shading}`;
    r.addEventListener('change', () => {
      if (r.checked) save({ view: { ...settings.view, shading } });
    });
    group.append(el('label', { className: 'check' }, r, words));
  }
  sec.append(el('h3', {}, TEXT.prefs.shading), group);
  for (const [key, words] of [['xray', TEXT.display.xray], ['faceOrientation', TEXT.display.faceOrientation]] as const) {
    const box = el('input', { type: 'checkbox', checked: v[key], id: `view-${key}` });
    box.setAttribute('role', 'switch');
    box.dataset.focus = `view-${key}`;
    box.addEventListener('change', () => save({ view: { ...settings.view, [key]: box.checked } }));
    sec.append(el('label', { className: 'check' }, box, words));
  }
  sec.append(el('p', { className: 'note' }, TEXT.prefs.viewNote));
  const zoom = el('input', { type: 'checkbox', checked: settings.zoomToMouse, id: 'zoom-to-mouse' });
  zoom.setAttribute('role', 'switch');
  zoom.dataset.focus = 'zoom-to-mouse';
  zoom.addEventListener('change', () => save({ zoomToMouse: zoom.checked }));
  sec.append(el('label', { className: 'check' }, zoom, TEXT.prefs.zoomToMouse), el('p', { className: 'note' }, TEXT.prefs.zoomToMouseNote));
  const icons = el('input', { type: 'checkbox', checked: settings.iconParts === 'game', id: 'icon-parts-game' });
  icons.setAttribute('role', 'switch');
  icons.dataset.focus = 'icon-parts-game';
  icons.addEventListener('change', () => save({ iconParts: icons.checked ? 'game' : 'drydock' }));
  sec.append(el('label', { className: 'check' }, icons, TEXT.prefs.iconPartsGame), el('p', { className: 'note' }, TEXT.prefs.iconPartsNote));
  sec.append(eyeRow(), previewBodyRow(), previewKeysRow());
  if (__DRYDOCK_PLANET__) sec.append(previewPlanetsRow(), previewCloudsRow());
  return sec;
}

/** Whose body Preview walks in: the default human's, or the user's own character's, once its file is picked in main's dialog. */
function previewBodyRow(): HTMLElement {
  const own = settings.previewCharacter;
  const row = chooseRow('preview-body', TEXT.prefs.previewBody, TEXT.prefs.previewBodies, settings.previewBody, (previewBody) => save({ previewBody }), TEXT.prefs.previewBodyNote);
  const mine = row.querySelector<HTMLInputElement>('#preview-body-mine')!;
  mine.disabled = own === null;
  const file = el('span', { className: own ? 'path' : 'path none', id: 'preview-character' }, own ? TEXT.prefs.characterEyes(own.file, `${shownLength(own.eyeFt)} ${settings.units}`) : TEXT.prefs.characterNone);
  const pick = el('button', { type: 'button', textContent: TEXT.prefs.choose, id: 'choose-character' });
  pick.dataset.focus = 'choose-character';
  pick.addEventListener('click', () => {
    void bridge.pickCharacter().then(
      (r) => {
        show(r.settings);
        say(r.text ?? '');
      },
      (e: unknown) => say(TEXT.prefs.notSaved(String(e))),
    );
  });
  row.append(prop(TEXT.prefs.previewCharacter, file, pick));
  if (own?.flies) row.append(el('p', { className: 'note' }, TEXT.prefs.characterFlies));
  return row;
}

/** Which of the game's two sets of keys Preview has. */
const previewKeysRow = (): HTMLElement =>
  chooseRow('preview-keys', TEXT.prefs.previewKeys, TEXT.prefs.previewKeySets, settings.previewKeys, (previewKeys) => save({ previewKeys }), TEXT.prefs.previewKeysNote);

/** How much of its planets Preview draws. */
const previewPlanetsRow = (): HTMLElement =>
  chooseRow('preview-planets', TEXT.prefs.previewPlanets, TEXT.prefs.previewPlanetLevels, settings.previewPlanets, (previewPlanets) => save({ previewPlanets }), TEXT.prefs.previewPlanetsNote);

/** Which clouds they have. */
const previewCloudsRow = (): HTMLElement =>
  chooseRow('preview-clouds', TEXT.prefs.previewClouds, TEXT.prefs.previewCloudKinds, settings.previewClouds, (previewClouds) => save({ previewClouds }), TEXT.prefs.previewCloudsNote);

/** One of a few, as radio buttons under a heading, with a note below. */
function chooseRow<T extends string>(name: string, heading: string, choices: Readonly<Record<T, string>>, now: T, choose: (value: T) => void, note: string): HTMLElement {
  const group = el('div');
  group.setAttribute('role', 'radiogroup');
  group.setAttribute('aria-label', heading);
  for (const [value, words] of Object.entries(choices) as [T, string][]) {
    const id = `${name}-${value}`;
    const r = el('input', { type: 'radio', name, value, checked: now === value, id });
    r.dataset.focus = id;
    r.addEventListener('change', () => {
      if (r.checked) choose(value);
    });
    group.append(el('label', { className: 'check' }, r, words));
  }
  return el('div', {}, el('h3', {}, heading), group, el('p', { className: 'note' }, note));
}

/** Stand here's eye height: a length in the unit shown, within EYE_LIMITS_FT, a refusal line under it, and "Use the default". */
function eyeRow(): HTMLElement {
  const label = TEXT.prefs.eyeHeight;
  const input = el('input', { type: 'text', value: shownLength(settings.eyeHeightFt), id: 'eye-height' });
  input.dataset.focus = 'eye-height';
  input.setAttribute('aria-label', label);
  const reset = el('button', { type: 'button', textContent: TEXT.prefs.useDefault, id: 'eye-height-default' });
  reset.dataset.focus = 'eye-height-default';
  reset.disabled = settings.eyeHeightFt === DEFAULT_SETTINGS.eyeHeightFt && settings.eyeHeightFrom === null;
  reset.addEventListener('click', () => save({ eyeHeightFt: DEFAULT_SETTINGS.eyeHeightFt, eyeHeightFrom: null }));
  const line = el('p', { className: 'note', id: 'eye-height-line' });
  line.setAttribute('role', 'alert');
  input.addEventListener('change', () => {
    const ft = parseLength(input.value, settings.units);
    const refuse = (text: string): void => {
      input.classList.add('bad');
      line.textContent = text;
    };
    if (ft === null) return refuse(TEXT.prefs.notALength(label));
    if (ft < EYE_LIMITS_FT[0] || ft > EYE_LIMITS_FT[1]) {
      const u = ` ${settings.units}`;
      return refuse(TEXT.prefs.gridRange(label, shownLimit(EYE_LIMITS_FT[0], settings.units, 'low') + u, shownLimit(EYE_LIMITS_FT[1], settings.units, 'high') + u));
    }
    input.classList.remove('bad');
    line.textContent = '';
    save({ eyeHeightFt: ft, eyeHeightFrom: null });
  });
  return el('div', {}, prop(label, input, el('span', { className: 'unit' }, settings.units), reset), line, el('p', { className: 'note' }, TEXT.prefs.eyeHeightNote));
}


// ------------------------------------------------------------------------------------------- Input

function inputSection(): HTMLElement {
  const sec = el('section', {}, el('h2', {}, TEXT.prefs.sections.input));
  const emulate = el('input', { type: 'checkbox', checked: settings.emulate3Button, id: 'emulate' });
  emulate.setAttribute('role', 'switch');
  emulate.dataset.focus = 'emulate';
  emulate.addEventListener('change', () => save({ emulate3Button: emulate.checked }));
  sec.append(el('label', { className: 'check' }, emulate, TEXT.prefs.emulate), el('p', { className: 'note' }, TEXT.prefs.emulateNote));

  sec.append(el('h3', {}, TEXT.prefs.keymap));
  const search = el('input', { type: 'search', placeholder: TEXT.prefs.filter, value: filter, id: 'filter' });
  search.setAttribute('aria-label', TEXT.prefs.filter);
  search.dataset.focus = 'filter';
  search.addEventListener('input', () => {
    filter = search.value;
    const list = document.getElementById('keymap');
    list?.replaceWith(keymapList());
  });
  const resetAllButton = el('button', { type: 'button', textContent: TEXT.prefs.resetAll, id: 'reset-all' });
  resetAllButton.dataset.focus = 'reset-all';
  resetAllButton.disabled = resetAll(settings.keymap, KEYMAP).length === settings.keymap.length;
  resetAllButton.addEventListener('click', () => {
    askingResetAll = true;
    render();
    document.getElementById('reset-all-yes')?.focus();
  });
  sec.append(el('div', { className: 'keymap-bar' }, el('label', { className: 'search' }, icon('search'), search), resetAllButton));
  if (askingResetAll) {
    const yes = el('button', { type: 'button', textContent: TEXT.prefs.resetAllYes, id: 'reset-all-yes' });
    const no = el('button', { type: 'button', textContent: TEXT.prefs.cancel });
    yes.addEventListener('click', () => {
      askingResetAll = false;
      save({ keymap: resetAll(settings.keymap, KEYMAP) });
    });
    no.addEventListener('click', () => {
      askingResetAll = false;
      render();
      $('reset-all').focus();
    });
    const ask = el('div', { className: 'ask' }, el('span', {}, TEXT.prefs.resetAllAsk), yes, no);
    ask.setAttribute('role', 'alertdialog');
    ask.setAttribute('aria-label', TEXT.prefs.resetAll);
    sec.append(ask);
  }
  sec.append(keymapList());
  return sec;
}

/** Where a chord's focus key and capture point: the row and the chord's place in it. */
const rowKey = (r: EditorRow): string => `${r.context}:${r.action}`;

function keymapList(): HTMLElement {
  const list = el('div', { id: 'keymap' });
  const groups = editorRows(defaultsNow(), settings.keymap, filter);
  if (groups.length === 0) list.append(el('p', { className: 'empty' }, TEXT.prefs.noMatch));
  const mine = keymapNow();
  for (const g of groups) {
    const head = el('h4', { id: `group-${g.context}` }, g.title);
    const rows = el('div', { className: 'group' });
    rows.setAttribute('role', 'list');
    rows.setAttribute('aria-labelledby', head.id);
    for (const r of g.rows) rows.append(keyRow(r, mine));
    list.append(head, rows);
  }
  return list;
}

function keyRow(r: EditorRow, mine: readonly Binding[]): HTMLElement {
  const row = el('div', { className: r.fixed !== undefined ? 'krow fixed' : 'krow' });
  row.setAttribute('role', 'listitem');
  row.dataset.action = r.action;
  row.dataset.context = r.context;
  const label = el('span', { className: r.changed ? 'label changed' : 'label', textContent: r.label });
  const chords = el('span', { className: 'chords' });
  const lines = el('div', { className: 'lines' });
  row.append(label, chords);

  if (r.fixed !== undefined) {
    // Grayed, the reason as its tooltip: its keys, or for a gesture riding on the select button its way.
    row.title = r.fixed;
    row.setAttribute('aria-disabled', 'true');
    const b = r.context === 'field' ? undefined : mine.find((x) => x.action === r.action && x.context === r.context);
    const words = r.chords.length ? [...new Set(r.chords.map(chordText))].join(TEXT.keys.or) : b ? shownOf(b, undefined, mine) : '';
    chords.append(el('span', {}, words));
    lines.append(el('span', { className: 'line' }, r.fixed));
    row.append(el('span'), lines);
    return row;
  }
  const action = r.action as ActionId;
  const context = r.context as KeyContext;
  const capturingHere = capture !== null && capture.action === action && capture.context === context;
  r.chords.forEach((c, i) => {
    const text = chordText(c);
    const isCapture = capturingHere && capture!.index === i;
    const change = el('button', { type: 'button', textContent: isCapture ? `${TEXT.prefs.capture}; ${TEXT.prefs.escCancels}` : text, title: TEXT.prefs.changeKey(text) });
    change.dataset.focus = `${rowKey(r)}:${i}`;
    if (isCapture) captureField(change);
    else change.addEventListener('click', () => startCapture(r, i));
    const off = el('button', { type: 'button', className: 'off', title: TEXT.prefs.removeKey(text) }, icon('x'));
    off.setAttribute('aria-label', TEXT.prefs.removeKey(text));
    off.dataset.focus = `${rowKey(r)}:${i}:off`;
    off.addEventListener('click', () => save({ keymap: setChord(settings.keymap, defaultsNow(), { action, context, index: i }, null) }));
    chords.append(el('span', { className: 'chord' }, change, off));
    const clash = clashText(mine, action, context, c);
    if (clash) lines.append(el('span', { className: 'line clash' }, clash));
    const caution = cautionText(action, c);
    if (caution) lines.append(el('span', { className: 'line' }, caution));
  });
  if (r.chords.length === 0 && !(capturingHere && capture!.index === 0)) chords.append(el('span', { className: 'none' }, TEXT.keys.none));
  const adding = capturingHere && capture!.index >= r.chords.length;
  if (adding) {
    const field = el('button', { type: 'button', textContent: `${TEXT.prefs.capture}; ${TEXT.prefs.escCancels}` });
    field.dataset.focus = `${rowKey(r)}:add`;
    captureField(field);
    chords.append(el('span', { className: 'chord' }, field));
  } else {
    const add = el('button', { type: 'button', className: 'add', title: TEXT.prefs.addKey }, icon('plus'));
    add.setAttribute('aria-label', `${TEXT.prefs.addKey}: ${r.label}`);
    add.dataset.focus = `${rowKey(r)}:add`;
    add.addEventListener('click', () => startCapture(r, r.chords.length));
    chords.append(add);
  }
  const tail = el('span');
  if (r.changed) {
    const reset = el('button', { type: 'button', textContent: TEXT.prefs.reset, title: TEXT.prefs.resetTip(r.label), className: 'reset' });
    reset.dataset.focus = `${rowKey(r)}:reset`;
    reset.addEventListener('click', () => save({ keymap: resetOne(settings.keymap, action, context) }));
    tail.append(reset);
  }
  row.append(tail);
  if (capturingHere && capture!.said) lines.append(el('span', { className: 'line refused' }, capture!.said));
  if (r.note) lines.append(el('span', { className: 'line' }, r.note));
  row.append(lines);
  return row;
}

// ------------------------------------------------------------------------------------------- capture

function startCapture(r: EditorRow, index: number): void {
  capture = { action: r.action as ActionId, context: r.context as KeyContext, index, row: r, said: null };
  press = null;
  render();
}

function endCapture(): void {
  capture = null;
  press = null;
  render();
}

/** A press the capture took: saved when the row takes it, else capture stays on and says what the row takes. */
function offer(press: Chord | null): void {
  if (!capture || press === null) return;
  // A click on Stand here's row is its double press.
  const at = capture;
  const chord = asRowGesture(defaultsNow().find((b) => b.action === at.action && b.context === at.context), press);
  const why = refusal(capture.row, chord);
  if (why) {
    capture.said = why;
    render();
    return;
  }
  const { action, context, index } = capture;
  capture = null;
  save({ keymap: setChord(settings.keymap, defaultsNow(), { action, context, index }, chord) });
}

/** Makes `b` the capture field: a press of a mouse button over it (a click, or a drag past 3 px) or a wheel turn. */
function captureField(b: HTMLButtonElement): void {
  b.classList.add('capturing');
  b.setAttribute('aria-live', 'polite');
  b.addEventListener('pointerdown', (e) => {
    e.preventDefault(); // no focus move, no autoscroll on the middle button
    if (press) return;
    b.setPointerCapture(e.pointerId);
    press = { button: e.button, at: [e.clientX, e.clientY], dragged: false, e };
  });
  b.addEventListener('pointermove', (e) => {
    if (press && !press.dragged && !isClick(press.at, [e.clientX, e.clientY])) press.dragged = true;
  });
  b.addEventListener('pointerup', (e) => {
    if (!press || e.button !== press.button) return;
    const p = press;
    press = null;
    offer(chordFromPointer(p.e, p.dragged ? 'drag' : 'click', MAC));
  });
  b.addEventListener('contextmenu', (e) => e.preventDefault());
  b.addEventListener('mouseup', (e) => e.preventDefault()); // the side buttons' back and forward
  b.addEventListener('auxclick', (e) => e.preventDefault());
  b.addEventListener(
    'wheel',
    (e) => {
      e.preventDefault();
      offer(chordFromWheel(e, MAC));
    },
    { passive: false },
  );
}

// A press anywhere but the capture field ends the capture.
window.addEventListener(
  'pointerdown',
  (e) => {
    if (capture && !(e.target instanceof Element && e.target.closest('button.capturing'))) {
      e.preventDefault();
      e.stopPropagation();
      endCapture();
    }
  },
  true,
);

// ------------------------------------------------------------------------------------------- Files, Claude, Units

function prop(name: string, ...control: Node[]): HTMLElement {
  return el('div', { className: 'prop' }, el('span', { className: 'name' }, name), el('span', { className: 'control' }, ...control));
}

function filesSection(): HTMLElement {
  const sec = el('section', {}, el('h2', {}, TEXT.prefs.sections.files));
  const path = el('span', { className: settings.defaultProject ? 'path' : 'path none', id: 'default-project' }, settings.defaultProject ?? TEXT.prefs.defaultProjectNone);
  if (settings.defaultProject) path.title = settings.defaultProject;
  const choose = el('button', { type: 'button', textContent: TEXT.prefs.choose, id: 'choose-project' });
  choose.dataset.focus = 'choose-project';
  choose.addEventListener('click', () => {
    void bridge.pickDefaultProject().then(show, (e: unknown) => say(TEXT.prefs.notSaved(String(e))));
  });
  const clear = el('button', { type: 'button', textContent: TEXT.prefs.clear, id: 'clear-project' });
  clear.dataset.focus = 'clear-project';
  clear.disabled = settings.defaultProject === null;
  clear.addEventListener('click', () => save({ defaultProject: null }));
  sec.append(prop(TEXT.prefs.defaultProject, path, choose, clear));

  // The library hook folder (Systems S1 Task 8): picked in main's folder dialog, never typed here; main checks it and saves it.
  const hook = el('span', { className: settings.libraryHookDir ? 'path' : 'path none', id: 'hook-folder' }, settings.libraryHookDir ?? TEXT.prefs.hookFolderNone);
  if (settings.libraryHookDir) hook.title = settings.libraryHookDir;
  const chooseHook = el('button', { type: 'button', textContent: TEXT.prefs.choose, id: 'choose-hook-folder' });
  chooseHook.dataset.focus = 'choose-hook-folder';
  chooseHook.addEventListener('click', () => {
    void bridge.pickHookFolder().then(
      (r) => {
        show(r.settings);
        say(r.text ?? '');
      },
      (e: unknown) => say(TEXT.prefs.notSaved(String(e))),
    );
  });
  sec.append(prop(TEXT.prefs.hookFolder, hook, chooseHook), el('p', { className: 'note' }, TEXT.prefs.hookFolderNote));

  const count = el('input', { type: 'number', min: '1', max: '20', step: '1', value: String(settings.recentCount), id: 'recent-count' });
  count.dataset.focus = 'recent-count';
  count.setAttribute('aria-label', TEXT.prefs.recentCount);
  count.addEventListener('change', () => {
    const n = Number(count.value);
    if (Number.isInteger(n) && n >= 1 && n <= 20) {
      count.classList.remove('bad');
      save({ recentCount: n });
    } else count.classList.add('bad');
  });
  sec.append(prop(TEXT.prefs.recentCount, count));
  return sec;
}

function claudeSection(): HTMLElement {
  const a = TEXT.aiAssistant;
  if (!agStatusLoaded) refreshAgStatus();
  const sec = el('section', {}, el('h2', {}, a.sectionTitle));
  const on = el('input', { type: 'checkbox', checked: settings.claudeEndpoint, id: 'claude' });
  on.setAttribute('role', 'switch');
  on.dataset.focus = 'claude';
  on.addEventListener('change', () => {
    // Enables/disables the endpoint quietly; main sends updated settings.
    void bridge.setClaude(on.checked).then(
      () => {
        refreshAgStatus();
        return bridge.settings().then(show);
      },
      (e: unknown) => {
        say(TEXT.prefs.notSaved(String(e)));
        void bridge.settings().then(show);
      },
    );
  });
  const toggleRow = el('div', { className: 'prop' }, el('label', { className: 'check' }, on, a.allowConnect));
  if (bridge.connectAi) {
    const connectBtn = el('button', { type: 'button', textContent: a.connectButton, id: 'ai-connect' });
    connectBtn.dataset.focus = 'ai-connect';
    connectBtn.addEventListener('click', () => {
      void bridge.connectAi?.().then(
        () => refreshAgStatus(),
        (e: unknown) => say(TEXT.prefs.notSaved(String(e))),
      );
    });
    toggleRow.append(el('span', { className: 'control' }, connectBtn));
  }
  sec.append(toggleRow, el('p', { className: 'note' }, TEXT.prefs.claudeNote));

  const providerNow = settings.aiProvider ?? 'auto';
  sec.append(
    chooseRow(
      'ai-provider',
      a.defaultLabel,
      { auto: a.auto, claude: a.claude, antigravity: a.antigravity },
      providerNow,
      (val) => save({ aiProvider: val === 'auto' ? null : val }),
      '',
    ),
  );

  if (bridge.antigravityPluginStatus) {
    const statusText =
      agStatus === null
        ? ''
        : !agStatus.installed
          ? a.pluginNotInstalled
          : agStatus.stale
            ? a.pluginOutdated
            : a.pluginInstalled;
    const controls: Node[] = [el('span', { className: agStatus?.installed && !agStatus.stale ? 'path' : 'path none', id: 'ag-plugin-status' }, statusText)];
    if (bridge.installAntigravityPlugin && agStatus !== null && (!agStatus.installed || agStatus.stale)) {
      const btn = el('button', {
        type: 'button',
        textContent: agStatus?.installed ? a.updatePlugin : a.installPlugin,
        id: 'ag-plugin-install',
      });
      btn.dataset.focus = 'ag-plugin-install';
      btn.addEventListener('click', () => {
        void bridge.installAntigravityPlugin?.().then(
          (r) => {
            if (!r.ok) say(r.message);
            else say('');
            refreshAgStatus();
          },
          (e: unknown) => say(TEXT.prefs.notSaved(String(e))),
        );
      });
      controls.push(btn);
    }
    if (bridge.removeAntigravityPlugin && agStatus?.installed) {
      const rm = el('button', { type: 'button', textContent: a.removePlugin, id: 'ag-plugin-remove' });
      rm.dataset.focus = 'ag-plugin-remove';
      rm.addEventListener('click', () => {
        void bridge.removeAntigravityPlugin?.().then(
          (r) => {
            if (!r.ok) say(r.message);
            else say('');
            refreshAgStatus();
          },
          (e: unknown) => say(TEXT.prefs.notSaved(String(e))),
        );
      });
      controls.push(rm);
    }
    sec.append(el('h3', {}, a.pluginTitle), prop(a.pluginTitle, ...controls), el('p', { className: 'note' }, a.agyPluginNote));
  }
  return sec;
}

function updatesSection(): HTMLElement {
  const on = el('input', { type: 'checkbox', checked: settings.checkForUpdates, id: 'check-updates' });
  on.dataset.focus = 'check-updates';
  on.addEventListener('change', () => save({ checkForUpdates: on.checked }));
  return el('section', {}, el('h2', {}, TEXT.prefs.sections.updates), el('label', { className: 'check' }, on, TEXT.prefs.checkForUpdates), el('p', { className: 'note' }, TEXT.prefs.checkForUpdatesNote));
}

function unitsSection(): HTMLElement {
  const sec = el('section', {}, el('h2', {}, TEXT.prefs.sections.units));
  const group = el('div');
  group.setAttribute('role', 'radiogroup');
  group.setAttribute('aria-label', TEXT.prefs.sections.units);
  for (const [u, words] of [['m', TEXT.units.metres], ['ft', TEXT.units.feet]] as const) {
    const r = el('input', { type: 'radio', name: 'units', value: u, checked: settings.units === u, id: `units-${u}` });
    r.dataset.focus = `units-${u}`;
    r.addEventListener('change', () => {
      if (r.checked) save({ units: u as Units });
    });
    group.append(el('label', { className: 'check' }, r, words));
  }
  sec.append(group, el('p', { className: 'note' }, TEXT.prefs.unitsNote));
  return sec;
}

/** A length in the unit shown, to three significant digits, without trailing zeros: 0.5, 0.3048, 100. */
const shownLength = (ft: number): string => String(Number(toDisplay(ft, settings.units).toPrecision(3)));

/** One grid or snap field: the value now in the unit shown, a refusal line under it, and "Use the default". */
function gridRow(which: 'sizeFt' | 'snapFt', label: string, limits: readonly [number, number]): HTMLElement {
  const now = gridSnapOf(settings);
  const input = el('input', { type: 'text', value: shownLength(which === 'sizeFt' ? now.gridFt : now.snapFt), id: `grid-${which}` });
  input.dataset.focus = `grid-${which}`;
  input.setAttribute('aria-label', label);
  const unit = el('span', { className: 'unit' }, settings.units);
  const reset = el('button', { type: 'button', textContent: TEXT.prefs.useDefault, id: `grid-default-${which}` });
  reset.dataset.focus = `grid-default-${which}`;
  reset.disabled = settings.grid[which] === null;
  reset.addEventListener('click', () => save({ grid: { ...settings.grid, [which]: null } }));
  const line = el('p', { className: 'note', id: `grid-line-${which}` });
  line.setAttribute('role', 'alert');
  input.addEventListener('change', () => {
    const ft = parseLength(input.value, settings.units);
    const refuse = (text: string): void => {
      input.classList.add('bad');
      line.textContent = text;
    };
    if (ft === null) return refuse(TEXT.prefs.notALength(label));
    if (ft < limits[0] || ft > limits[1]) {
      const u = ` ${settings.units}`;
      return refuse(TEXT.prefs.gridRange(label, shownLimit(limits[0], settings.units, 'low') + u, shownLimit(limits[1], settings.units, 'high') + u));
    }
    input.classList.remove('bad');
    line.textContent = '';
    save({ grid: { ...settings.grid, [which]: ft } });
  });
  return el('div', {}, prop(label, input, unit, reset), line);
}

function gridSection(): HTMLElement {
  const sec = el('section', {}, el('h2', {}, TEXT.prefs.sections.grid));
  sec.append(gridRow('sizeFt', TEXT.prefs.gridSize, GRID_LIMITS_FT.grid), gridRow('snapFt', TEXT.prefs.snapStep, GRID_LIMITS_FT.snap), el('p', { className: 'note' }, TEXT.prefs.gridNote));
  return sec;
}

// ------------------------------------------------------------------------------------------- Rooms

/** What a new room comes with, which touches no room that is there, and what resizing a room made outside Drydock does. */
function roomsSection(): HTMLElement {
  const t = TEXT.interior.newRoom.prefs;
  const sec = el('section', {}, el('h2', {}, TEXT.prefs.sections.rooms));
  const radios = <K extends 'newRoomWalls' | 'newRoomPictures' | 'hallwayEnds' | 'newRoomLight' | 'resizeWalked'>(key: K, title: string, choices: readonly (readonly [Settings[K], string])[]): void => {
    const group = el('div');
    group.setAttribute('role', 'radiogroup');
    group.setAttribute('aria-label', title);
    for (const [value, words] of choices) {
      const id = `${key}-${value ?? 'ask'}`;
      const r = el('input', { type: 'radio', name: key, value: String(value), checked: settings[key] === value, id });
      r.dataset.focus = id;
      r.addEventListener('change', () => {
        if (r.checked) save({ [key]: value });
      });
      group.append(el('label', { className: 'check' }, r, words));
    }
    sec.append(el('h3', {}, title), group);
  };
  radios('newRoomWalls', t.walls, [['plain', TEXT.interior.newRoom.plain], ['none', TEXT.interior.newRoom.none]]);
  radios('newRoomPictures', t.pictures, [['own', TEXT.interior.newRoom.ownPictures], ['walls', TEXT.interior.newRoom.asWalls], ['plain', TEXT.interior.newRoom.flat]]);
  sec.append(el('p', { className: 'note' }, TEXT.interior.newRoom.picturesCost));
  const e = TEXT.interior.hallShape;
  radios('hallwayEnds', e.newEnds, [['open', e.open_], ['walled', e.walled]]);
  radios('newRoomLight', t.light, [['Bright', t.bright], ['Dim', t.dim], ['Dark', t.dark]]);
  sec.append(el('p', { className: 'note' }, t.note));
  const r = TEXT.interior.found.prefs;
  radios('resizeWalked', r.title, [['leave', r.leave], ['remake', r.remake]]);
  sec.append(el('p', { className: 'note' }, r.note));
  return sec;
}

// ------------------------------------------------------------------------------------------- keys

window.addEventListener(
  'keydown',
  (e) => {
    if (capture) {
      // While capturing, every key is the capture's: Esc cancels it, a modifier alone waits for the real key.
      e.preventDefault();
      e.stopPropagation();
      if (e.repeat) return;
      if (e.key === 'Escape') return endCapture();
      offer(chordFromKey(e, MAC));
      return;
    }
    if (e.key === 'Escape') {
      e.preventDefault();
      if (askingResetAll) {
        askingResetAll = false;
        render();
        return;
      }
      bridge.close();
      return;
    }
    if (sectionKeys(e)) {
      e.preventDefault();
      return;
    }
    // Close's key, as the user's keymap has it (Ctrl+W at first), closes this window too.
    if (actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, ['window'], keymapNow()) === 'file.close') {
      e.preventDefault();
      bridge.close();
    }
  },
  true,
);

// ------------------------------------------------------------------------------------------- start

async function start(): Promise<void> {
  bridge.onSettings(show);
  try {
    settings = await bridge.settings();
    if (await bridge.updates()) SECTIONS.push('updates');
  } catch (e) {
    say(TEXT.prefs.notSaved(String(e)));
  }
  render();
  $(`tab-${section}`).focus();
  document.body.dataset.state = 'ready';
}

// Every edit starts from the keymap list main sent last (settings.keymap), so entries for actions this version doesn't
// know go back as they were read.
selectsNumbers(document);
void start();
