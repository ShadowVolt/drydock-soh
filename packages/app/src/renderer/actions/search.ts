// SPDX-License-Identifier: MIT
// F3's list: every action the view's mode can run by id, with its label, its keys from the user's keymap and whether it
// can run now (searchEntries), and the order a typed search puts them in (rankSearch). The box itself is
// view/search-box.ts.
//
// Prior art: Blender's Menu Search (F3), which finds operators by name and shows each one's shortcut; command palettes
// such as VS Code's Ctrl+Shift+P, which match the starts of words and keep the closest matches first.
import { HULL_TOOL_LIST, type HullToolOp } from '../../shared/hull-tool-list';
import { HULL_TOOL_KEYS, keysText, type ActionId, type Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import type { ActionRegistry, Availability } from './registry';

export interface SearchEntry {
  readonly id: ActionId;
  readonly label: string;
  /** Its keys as F1 writes them ('X or Delete', 'M in the tool menu'), "no key" when they were all taken off, else ''. */
  readonly keys: string;
  readonly available: Availability;
  /** Another word it is looked for by, which its label hasn't. */
  readonly also?: string;
}

/** The edit-mode keys of the hull tools (tool.inset for hull.inset): their key shows on the tool's own entry instead. */
const HULL_KEY_ACTIONS: ReadonlySet<ActionId> = new Set(Object.values(HULL_TOOL_KEYS));

/** An action's short name: TEXT.actions, or TEXT.hullTools for a hull tool; undefined when it has none. */
function labelOf(id: ActionId): string | undefined {
  if (id.startsWith('hull.')) return TEXT.hullTools[id.slice('hull.'.length) as HullToolOp];
  return (TEXT.actions as Readonly<Record<string, string>>)[id];
}

/**
 * The keys of `rows`, joined as one binding's chords are ('Numpad 1 or 1'), then `after`. Rows with no key left say
 * "no key" only when none of the others has one.
 */
function keysOf(rows: readonly Binding[], after = ''): string {
  const texts = rows.map((b) => keysText(b));
  const keyed = [...new Set(texts.filter((t) => t !== '' && t !== TEXT.keys.none))];
  if (keyed.length) return `${keyed.join(TEXT.keys.or)}${after}`;
  return texts.includes(TEXT.keys.none) ? TEXT.keys.none : '';
}

/** Mouse actions F3 lists all the same: each also has a menu item that waits for the click (View › Stand Here). */
const MENU_BUTTON_ACTIONS: ReadonlySet<ActionId> = new Set<ActionId>(['view.standHere']);

/**
 * The entries F3 lists in `mode`: each action registered there with a label, once, in `keymap`'s order (the hull tools
 * after, in the shelf's order). Its keys are those of its rows in the window or the mode; a tool's letter, which works
 * only in the tool menu, reads "M in the tool menu"; an action with no row (a menu's) has none. Left out: the mouse
 * rows (Stand here's aside: its menu item runs it too), the keys of a running move (`transform`), of a walk (`walk`) or
 * of the loft's rings alone, the hull tools' key actions (their key is on the tool's entry) and F3 itself. `keymap` is the user's (LiveSettings.keymap), so a rebinding shows at once.
 */
export function searchEntries(r: ActionRegistry, keymap: readonly Binding[], mode: 'object' | 'edit'): SearchEntry[] {
  const out: SearchEntry[] = [];
  const seen = new Set<ActionId>();
  const live = (b: Binding): boolean => b.context === 'window' || b.context === mode;
  const add = (id: ActionId): void => {
    if (seen.has(id)) return;
    seen.add(id);
    if (id === 'search.menu' || HULL_KEY_ACTIONS.has(id)) return;
    const label = labelOf(id);
    if (label === undefined) return;
    let keys: string;
    if (id.startsWith('hull.')) {
      const key = HULL_TOOL_KEYS[id.slice('hull.'.length) as HullToolOp];
      keys = key ? keysOf(keymap.filter((b) => b.action === key && live(b))) : '';
    } else {
      const rows = keymap.filter((b) => b.action === id);
      if (rows.some((b) => b.input === 'button') && !MENU_BUTTON_ACTIONS.has(id)) return;
      const here = rows.filter(live);
      if (here.length) keys = keysOf(here);
      else if (rows.length && rows.every((b) => b.context === 'toolMenu')) keys = keysOf(rows, TEXT.keys.context.toolMenu);
      else if (rows.length === 0) keys = '';
      else return; // the other mode's, a running move's, a walk's or the loft rings' alone
    }
    const available = r.available(id, mode);
    if (available === null) return; // nothing runs it in this mode
    const also = (TEXT.searchAlso as Readonly<Partial<Record<ActionId, string>>>)[id];
    out.push({ id, label, keys, available, ...(also === undefined ? {} : { also }) });
  };
  for (const b of keymap) add(b.action);
  for (const t of HULL_TOOL_LIST) add(`hull.${t.op}` as ActionId);
  for (const id of r.registered()) add(id);
  return out;
}

/** The words of a text, lowercased: letters and digits between anything else ('Push-pull' is push and pull). */
const wordsOf = (s: string): string[] => s.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);

/**
 * The chords of an entry's key text, lowercased: its " or " and " in the tool menu" are not keys, and "no key" is none.
 */
function chordsOf(keys: string): string[] {
  if (keys === '' || keys === TEXT.keys.none) return [];
  const bare = keys.endsWith(TEXT.keys.context.toolMenu) ? keys.slice(0, -TEXT.keys.context.toolMenu.length) : keys;
  return bare.split(TEXT.keys.or).map((c) => c.toLowerCase());
}

/** Whether `q` appears in `chord` where a key's words start: at its start or after a +, a space or a sign ('d' in 'shift+d'). */
function inChord(q: string, chord: string): boolean {
  for (let i = chord.indexOf(q); i >= 0; i = chord.indexOf(q, i + 1)) {
    if (i === 0 || !/[\p{L}\p{N}]/u.test(chord[i - 1]!)) return true;
  }
  return false;
}

/**
 * `entries` for a typed `query`: each word of it (split at spaces, any case) must start a word of the label (or of the other word it is looked for by) or appear
 * in the key text, at the start of a key's words. Those that can run now come first; within each, the label's start
 * matched first, then the starts of its words, then the rest (a key or the other word matched); then the shorter label; then the order
 * given. An empty query keeps every entry, those that can run first, in the order given.
 */
export function rankSearch(query: string, entries: readonly SearchEntry[]): SearchEntry[] {
  const q = query.toLowerCase().split(/\s+/).filter(Boolean);
  const scored: { e: SearchEntry; i: number; rank: number }[] = [];
  entries.forEach((e, i) => {
    if (q.length === 0) {
      scored.push({ e, i, rank: 0 });
      return;
    }
    const label = wordsOf(e.label);
    const also = wordsOf(e.also ?? '');
    const chords = chordsOf(e.keys);
    let byLabel = true;
    for (const w of q) {
      const inLabel = label.some((l) => l.startsWith(w));
      if (!inLabel && !also.some((l) => l.startsWith(w)) && !chords.some((c) => inChord(w, c))) return;
      if (!inLabel) byLabel = false;
    }
    const rank = !byLabel ? 2 : (label[0]?.startsWith(q[0]!) ?? false) ? 0 : 1;
    scored.push({ e, i, rank });
  });
  const off = (e: SearchEntry): number => (e.available === true ? 0 : 1);
  scored.sort((a, b) => off(a.e) - off(b.e) || a.rank - b.rank || (q.length ? a.e.label.length - b.e.label.length : 0) || a.i - b.i);
  return scored.map((s) => s.e);
}
