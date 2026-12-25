// SPDX-License-Identifier: MIT
// The keymap editor's model, with no DOM: the rows the Preferences page lists, the chord a key, button or wheel turn
// makes, whether a row takes it, the user's overrides after a change or a reset, and the clash and caution lines under
// a row. The page (prefs.ts) draws what this gives and sends the overrides to main.
//
// Prior art: Blender's Preferences › Keymap: the keymap listed by editor and searched by name or key, a capture field
// that takes the next press, a reset for one item and for the whole keymap, and conflicts reported with both kept.
import {
  chordKind,
  chordText,
  contextsOverlap,
  effectiveKeymap,
  FIELD_CHORDS,
  sameChord,
  type ActionId,
  type Binding,
  type Chord,
  type KeyContext,
  type KeyOverride,
  ofPreview,
} from '../shared/keys';
import { TEXT } from '../shared/text';

/** The text fields' own chords, one row each: a group of the editor's, never a context of the keymap. */
export type FieldAction = 'field.undo' | 'field.redo' | 'field.selectAll' | 'field.copy' | 'field.cut' | 'field.paste';

export interface EditorRow {
  action: ActionId | FieldAction;
  context: KeyContext | 'field';
  label: string;
  /** The chords it has now: the user's when they changed it, else the default's. */
  chords: readonly Chord[];
  /** Whether the user's keymap changes it (Reset shows). */
  changed: boolean;
  /** Why it can't be rebound (grayed, as a tooltip); left out when it can. */
  fixed?: string;
  input: Binding['input'];
  /** A line under the row (the zoom rows: an open tool's wheel comes first). */
  note?: string;
}

/** The groups in the editor's order. */
const ORDER: readonly (KeyContext | 'field')[] = ['window', 'object', 'edit', 'loft', 'transform', 'toolMenu', 'walk', 'preview', 'helm', 'command', 'navigation', 'engineer', 'fireControl', 'power', 'sensors', 'shields', 'surgery', 'transporter', 'uv', 'knife', 'field'];

/** The labels of FIELD_CHORDS' rows, in its order (undo, redo, select all, copy, cut, paste). */
const FIELD_ROWS: readonly [FieldAction, string][] = [
  ['field.undo', TEXT.prefs.field.undo],
  ['field.redo', TEXT.prefs.field.redo],
  ['field.selectAll', TEXT.prefs.field.selectAll],
  ['field.copy', TEXT.prefs.field.copy],
  ['field.cut', TEXT.prefs.field.cut],
  ['field.paste', TEXT.prefs.field.paste],
];

/** An action's label as the editor lists it (TEXT.actions); its id for an action with none. */
export function labelOf(action: string): string {
  return (TEXT.actions as Readonly<Record<string, string>>)[action] ?? action;
}

/** Whether two chord lists are the same presses in the same order. */
function sameChords(a: readonly Chord[], b: readonly Chord[]): boolean {
  return a.length === b.length && a.every((c, i) => sameChord(c, b[i]!));
}

/** A chord with only its own fields, and only the modifiers held (as settings.json keeps it). */
function plain(c: Chord): Chord {
  return { code: c.code, ...(c.ctrl ? { ctrl: true } : {}), ...(c.shift ? { shift: true } : {}), ...(c.alt ? { alt: true } : {}), ...(c.gesture ? { gesture: c.gesture } : {}) };
}

/**
 * The editor's rows of `keymap` (the default, KEYMAP) with the user's `overrides`, grouped by context in the order
 * Window, Object mode, Edit mode, Loft, Transform, Tool menu, Walk, Preview, its stations, UV editor, then a read-only Text fields group (FIELD_CHORDS). With a
 * `filter`, only the rows whose label or key text holds it (case-insensitive), and only the groups left with a row.
 */
export function editorRows(keymap: readonly Binding[], overrides: readonly KeyOverride[], filter: string): { context: KeyContext | 'field'; title: string; rows: EditorRow[] }[] {
  const mine = effectiveKeymap(overrides, keymap);
  const rows: EditorRow[] = mine.map((b, i) => {
    const base = keymap[i]!;
    const row: EditorRow = { action: b.action, context: b.context, label: b.label ?? labelOf(b.action), chords: b.chords, changed: !sameChords(b.chords, base.chords), input: b.input };
    if (b.fixed !== undefined) row.fixed = b.fixed;
    if (b.input === 'keyOrWheel') row.note = TEXT.prefs.wheelNote;
    return row;
  });
  FIELD_CHORDS.chords.forEach((c, i) => {
    const [action, label] = FIELD_ROWS[i] ?? FIELD_ROWS[0]!;
    rows.push({ action, context: 'field', label, chords: [c], changed: false, fixed: FIELD_CHORDS.fixed, input: 'key' });
  });
  const want = filter.trim().toLowerCase();
  const shown = want === '' ? rows : rows.filter((r) => r.label.toLowerCase().includes(want) || r.chords.some((c) => chordText(c).toLowerCase().includes(want)));
  return ORDER.map((context) => ({ context, title: TEXT.prefs.contexts[context], rows: shown.filter((r) => r.context === context) })).filter((g) => g.rows.length > 0);
}

/** Whether a key code is a modifier key itself (Ctrl, Shift, Alt, Cmd or the Windows key, left or right). */
const isModifierKey = (code: string): boolean => /^(?:Control|Shift|Alt|Meta|OS)(?:Left|Right)?$/.test(code);

/** The modifiers of an event as a chord's: Cmd is the app's Ctrl on a Mac (ctrlHeld), Ctrl elsewhere. */
function mods(e: { ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey: boolean }, mac: boolean): { ctrl?: true; shift?: true; alt?: true } {
  return { ...((mac ? e.metaKey : e.ctrlKey) ? { ctrl: true as const } : {}), ...(e.shiftKey ? { shift: true as const } : {}), ...(e.altKey ? { alt: true as const } : {}) };
}

/** The chord a key press makes, or null for a modifier pressed alone (capture waits for the real key). */
export function chordFromKey(e: { code: string; ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey: boolean }, mac: boolean): Chord | null {
  if (e.code === '' || isModifierKey(e.code)) return null;
  return { code: e.code, ...mods(e, mac) };
}

/** The chord a mouse button pressed over the capture field makes: its button, the modifiers, and click or drag. */
export function chordFromPointer(e: { button: number; ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey: boolean }, gesture: 'click' | 'drag', mac: boolean): Chord {
  return { code: `Mouse${e.button}`, ...mods(e, mac), gesture };
}

/**
 * The chord a capture gives a row: a click on a row whose default chords are double presses (Stand here) becomes the
 * double press of that button, so the row keeps its gesture; any other chord as it is.
 */
export function asRowGesture(row: Pick<Binding, 'chords'> | undefined, chord: Chord): Chord {
  const doubles = row !== undefined && row.chords.length > 0 && row.chords.every((c) => c.gesture === 'double');
  return doubles && chord.gesture === 'click' ? { ...chord, gesture: 'double' } : chord;
}

/** The chord a wheel turn makes: WheelUp for a turn away from the user (deltaY below 0), else WheelDown; null for none. */
export function chordFromWheel(e: { deltaY: number; ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey: boolean }, mac: boolean): Chord | null {
  if (e.deltaY === 0) return null;
  return { code: e.deltaY < 0 ? 'WheelUp' : 'WheelDown', ...mods(e, mac) };
}

/** Whether a row takes a chord by its kind: key rows keys, button rows mouse buttons, the zoom rows keys and wheel turns. */
export function accepts(row: Pick<EditorRow, 'input'>, chord: Chord): boolean {
  const kind = chordKind(chord);
  if (row.input === 'button') return kind === 'button';
  if (kind === 'key') return chord.gesture === undefined;
  return row.input === 'keyOrWheel' && kind === 'wheel';
}

/**
 * Why a row won't take a chord, as the capture field says it while it waits on: the kind it takes ("Frame All takes a
 * key"), or for a tool menu row a chord with Ctrl, Shift or Alt (the floating menu matches plain keys). Null when it does.
 */
export function refusal(row: Pick<EditorRow, 'input' | 'label' | 'context'>, chord: Chord): string | null {
  if (!accepts(row, chord)) return TEXT.prefs.takes(row.label, TEXT.prefs.kinds[row.input]);
  if (row.context === 'toolMenu' && (chord.ctrl || chord.shift || chord.alt)) return TEXT.prefs.plainOnly(row.label);
  return null;
}

/**
 * The overrides after a change to one chord of a row: `at.index` past the end adds `chord`, `chord` null takes the chord
 * at `at.index` off. A chord the row has already is not added twice. When the row's chords come out as its default's,
 * its entry is dropped; other entries, those of actions this version doesn't know among them, stay as they were. A
 * fixed row, or one `base` doesn't have, changes nothing.
 */
export function setChord(overrides: readonly KeyOverride[], base: readonly Binding[], at: { action: ActionId; context: KeyContext; index: number }, chord: Chord | null): KeyOverride[] {
  const row = base.find((b) => b.action === at.action && b.context === at.context);
  if (!row || row.fixed !== undefined) return [...overrides];
  const now = effectiveKeymap(overrides, [row])[0]!.chords.map(plain);
  let next: Chord[];
  if (chord === null) next = now.filter((_, i) => i !== at.index);
  else if (at.index >= now.length) next = [...now, plain(chord)];
  else next = now.map((c, i) => (i === at.index ? plain(chord) : c));
  next = next.filter((c, i) => next.findIndex((d) => sameChord(c, d)) === i);
  const mine = (o: KeyOverride) => o.action === at.action && o.context === at.context;
  if (sameChords(next, row.chords)) return overrides.filter((o) => !mine(o));
  const entry: KeyOverride = { action: at.action, context: at.context, chords: next };
  const where = overrides.findIndex(mine);
  if (where < 0) return [...overrides, entry];
  return overrides.flatMap((o, i) => (i === where ? [entry] : mine(o) ? [] : [o]));
}

/** The overrides with one row's entry taken out: its default keys come back. */
export function resetOne(overrides: readonly KeyOverride[], action: ActionId, context: KeyContext): KeyOverride[] {
  return overrides.filter((o) => !(o.action === action && o.context === context));
}

/** Reset All to Defaults: every row of `base` back to its keys. Entries for rows `base` doesn't have (a newer version's) stay. */
export function resetAll(overrides: readonly KeyOverride[], base: readonly Binding[]): KeyOverride[] {
  return overrides.filter((o) => !base.some((b) => b.action === o.action && b.context === o.context));
}

/** Whether two chords answer one press, counting a row that matches with any modifier held (a transform's Enter and Esc). */
function answersOne(a: Chord, aAny: boolean, b: Chord, bAny: boolean): boolean {
  if (aAny || bAny) return a.code === b.code && a.gesture === b.gesture;
  return sameChord(a, b);
}

/**
 * The line under a row when another action answers its `chord` in a context live at the same time (the same context, or
 * the window's and a mode's): "Also Save in Window", the first such row of `keymap`, the user's keymap. The fixed typed
 * keys of a transform count too. In Preview a chord with more modifiers goes before one with fewer (keys.ts actionFor), so those two aren't one press. Another row of the same action isn't a clash. Null when none answers it.
 */
export function clashText(keymap: readonly Binding[], action: ActionId, context: KeyContext, chord: Chord): string | null {
  const self = keymap.find((b) => b.action === action && b.context === context);
  const selfAny = self?.anyModifiers === true;
  const mods = (c: Chord): string => `${!!c.ctrl}${!!c.shift}${!!c.alt}`;
  for (const b of keymap) {
    if (b.action === action || !contextsOverlap(b.context, context)) continue;
    if (b.chords.some((c) => answersOne(chord, selfAny, c, b.anyModifiers === true) && (!ofPreview(context) || mods(c) === mods(chord)))) return TEXT.prefs.alsoBound(b.label ?? labelOf(b.action), TEXT.prefs.contexts[b.context]);
  }
  return null;
}

/**
 * A caution under a row's chord, or null: Select on the right button, where a right click keeps a handle drag but
 * cancels G, R or S (their fixed mouse cancel); or Ctrl+Alt with a key that types, which some layouts use for a
 * character (AltGr is Ctrl+Alt on Windows).
 */
export function cautionText(action: ActionId, chord: Chord): string | null {
  if (action === 'select.click' && chord.code === 'Mouse2') return TEXT.prefs.rightSelect;
  if (chord.ctrl && chord.alt && chordKind(chord) === 'key' && chordText({ code: chord.code }).length === 1) return TEXT.prefs.altGr;
  return null;
}
