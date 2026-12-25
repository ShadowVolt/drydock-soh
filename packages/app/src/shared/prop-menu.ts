// SPDX-License-Identifier: MIT
// The prop menu state (prop library plan, Task 12): what the selection and the window are to the prop entries, worked
// out by one function. The page sends it to main with the Object menu's state (ModelMenuState.props), main grays its
// menu entries by it (model-menus.ts, menu.ts), and the page's actions read the same fields for their own `available`
// and F3 (renderer/props/prop-actions.ts), so the menu, F3 and the action agree, with the same reason.
//
// Prior art: Blender's operator poll, one function the menu entry, F3 and the key all ask.
import * as api from '@drydock-soh/core/api';
import { TEXT } from './text';

export interface PropMenuState {
  /** Some selected part is in a linked placed prop (Make Local, Revert Overrides). */
  readonly placed: boolean;
  /**
   * Some selected placed part has an override (its paint or shape differs from its cached library part), or a placed
   * prop selected whole has deleted parts to bring back (Revert Overrides).
   */
  readonly overridden: boolean;
  /**
   * Nothing selected has an override, but a placed prop selected only in part has deleted parts: selecting all of it
   * lets Revert Overrides bring them back (its own reason).
   */
  readonly revertWhole: boolean;
  /** The design is a prop library (Object › Prop's library entries, Add › Prop grayed). */
  readonly library: boolean;
  /** Make Prop from Selection can run on the selection (propLibraryWhy 'make'). */
  readonly canMake: boolean;
  /** Update Prop from Selection can run on the selection (propLibraryWhy 'update'). */
  readonly canUpdate: boolean;
  /** Dissolve Prop can run on the selection (propLibraryWhy 'dissolve'). */
  readonly canDissolve: boolean;
  /** For File › Prop Library (Revision 1, M5): the window has a project folder (Open Prop Library). */
  readonly project: boolean;
  /** The design has placed props (Reload Library). */
  readonly anyPlaced: boolean;
  /** A library the design names is missing, another library or outside (Relocate Library…). */
  readonly relocatable: boolean;
  /**
   * Parts of placed props are selected with other parts, so Duplicate Linked can't take them in one go: worked out by
   * propMenuState over the ids Duplicate Linked's run checks, which the Object menu passes (view/context-menu.ts).
   */
  readonly mixed: boolean;
}

/** Every field false: a state with no prop in sight. */
export const NO_PROPS: PropMenuState = Object.freeze({ placed: false, overridden: false, revertWhole: false, library: false, canMake: false, canUpdate: false, canDissolve: false, project: false, anyPlaced: false, relocatable: false, mixed: false });

const FIELDS = Object.keys(NO_PROPS) as (keyof PropMenuState)[];

/** A page-sent prop state with every field checked (main's modelState): each field a yes or no, extra fields dropped; else null. */
export function propMenuStateOf(v: unknown): PropMenuState | null {
  if (v === null || typeof v !== 'object' || Array.isArray(v)) return null;
  const o = v as Record<string, unknown>;
  if (!FIELDS.every((k) => typeof o[k] === 'boolean')) return null;
  return Object.fromEntries(FIELDS.map((k) => [k, o[k]])) as unknown as PropMenuState;
}

/** Each part id of the library in `c` to the key of the prop holding it; empty for a design that isn't a library. */
export function propIndex(c: api.Companion): Map<number, string> {
  const out = new Map<number, string>();
  const lib = api.libraryOf(c);
  for (const [key, prop] of Object.entries(lib?.props ?? {})) for (const id of Object.values(prop.members)) out.set(id, key);
  return out;
}

/** The props the selection's parts belong to: 'none', one prop's key, or 'two' for two or more. */
export function propTarget(c: api.Companion, ids: readonly number[]): 'none' | string | 'two' {
  const index = propIndex(c);
  const keys = new Set<string>();
  for (const id of ids) {
    const key = index.get(id);
    if (key !== undefined) keys.add(key);
  }
  return keys.size === 0 ? 'none' : keys.size === 1 ? [...keys][0]! : 'two';
}

/** The name of prop `key` in `c`'s library. */
const propNameOf = (c: api.Companion, key: string): string => api.libraryOf(c)?.props[key]?.name ?? key;

/**
 * Whether Make Prop from Selection ('make'), Update Prop from Selection ('update') or Dissolve Prop ('dissolve') can
 * run on parts `ids` of `d`: true, or why not, with each part named by `label`. Every one needs a library design and
 * parts selected. Make needs none of them in a prop (the reason names the first and points at Update Prop); Update
 * needs parts of exactly one prop (with any free parts to add); Dissolve needs every selected part in one prop. Make and
 * Update also need nothing core's propPartsProblem refuses (its words). The actions and F3 ask it with the parts' labels
 * (renderer/props/prop-actions.ts), and propMenuState asks it for the menus, so the two never disagree.
 */
export function propLibraryWhy(d: api.Design, c: api.Companion, ids: readonly number[], needs: 'make' | 'update' | 'dissolve', label: (id: number) => string): true | string {
  if (api.libraryOf(c) === null) return TEXT.props.notLibrary;
  if (!ids.length) return TEXT.menu.needsParts;
  const index = propIndex(c);
  if (needs === 'make') {
    const owned = ids.find((id) => index.has(id));
    if (owned !== undefined) return TEXT.props.inProp(label(owned), propNameOf(c, index.get(owned)!));
    return api.propPartsProblem(d, ids) ?? true;
  }
  const target = propTarget(c, ids);
  if (target === 'none') return TEXT.props.noProp;
  if (target === 'two') return TEXT.props.twoProps;
  if (needs === 'update') return api.propPartsProblem(d, ids) ?? true;
  const loose = ids.find((id) => index.get(id) !== target);
  return loose === undefined ? true : TEXT.props.notAllInProp(label(loose), propNameOf(c, target));
}

/** The last propOverrides worked out, by the design and companion it was for: the state is asked often between steps. */
let memo: { d: api.Design; c: api.Companion; overrides: ReadonlyMap<number, api.PartOverride> } | null = null;

function overridesOf(d: api.Design, c: api.Companion): ReadonlyMap<number, api.PartOverride> {
  if (memo?.d !== d || memo.c !== c) memo = { d, c, overrides: api.propOverrides(d, c) };
  return memo.overrides;
}

/**
 * The placed props parts `ids` of `c` touch, by key, each with the selected parts in it and whether all its pickable
 * parts are selected (those in `off`, hidden, locked or outside local view, don't count, as for Duplicate Linked); and
 * whether some selected part is in none.
 */
export function placedTouched(c: api.Companion, ids: readonly number[], off: ReadonlySet<number> = new Set()): { props: Map<string, { ids: number[]; whole: boolean }>; free: boolean } {
  const props = new Map<string, { ids: number[]; whole: boolean }>();
  let free = false;
  const placed = api.placedPropsOf(c).placed;
  for (const id of ids) {
    const at = api.placedOf(c, id);
    if (at === null) {
      free = true;
      continue;
    }
    const hit = props.get(at.key) ?? { ids: [], whole: false };
    hit.ids.push(id);
    props.set(at.key, hit);
  }
  for (const [key, hit] of props) hit.whole = placed[key]!.parts.every((p) => off.has(p.id) || hit.ids.includes(p.id));
  return { props, free };
}

/**
 * What Revert Overrides reverts for parts `ids`: a placed prop selected whole (`off` as placedTouched) with anything to
 * revert by its key, else each overridden selected part.
 */
export function revertTargets(d: api.Design, c: api.Companion, ids: readonly number[], off: ReadonlySet<number> = new Set()): api.PropTarget[] {
  const touched = placedTouched(c, ids, off);
  if (!touched.props.size) return [];
  const overrides = overridesOf(d, c);
  const placed = api.placedPropsOf(c).placed;
  const out: api.PropTarget[] = [];
  for (const [key, hit] of touched.props) {
    const p = placed[key]!;
    if (hit.whole && (p.removed.length > 0 || p.parts.some((x) => overrides.has(x.id)))) out.push({ placed: key });
    else if (!hit.whole) for (const id of hit.ids) if (overrides.has(id)) out.push({ part: id });
  }
  return out;
}

/**
 * The prop menu state for parts `ids` of `d` (its companion `c`; hidden, locked and outside local view left out by the
 * caller, and given in `off` so a placed prop counts as selected whole without them) and the window's libraries `libs`
 * (from the page's PropLibraries): see PropMenuState for each field. `duplicating` is the parts Duplicate Linked takes,
 * when the caller's differ from `ids` (the Object menu's: the parts that can move); `mixed` is read from them.
 */
export function propMenuState(
  d: api.Design,
  c: api.Companion,
  ids: readonly number[],
  libs: { project: boolean; relocatable: boolean },
  off: ReadonlySet<number> = new Set(),
  duplicating: readonly number[] = ids,
): PropMenuState {
  const library = api.libraryOf(c) !== null;
  const all = api.placedPropsOf(c).placed;
  const anyPlaced = Object.keys(all).length > 0;
  const touched = anyPlaced ? placedTouched(c, ids, off) : { props: new Map<string, { ids: number[]; whole: boolean }>(), free: ids.length > 0 };
  const placed = touched.props.size > 0;
  const overridden = placed && revertTargets(d, c, ids, off).length > 0;
  const dup = !anyPlaced ? { props: { size: 0 }, free: false } : duplicating === ids ? touched : placedTouched(c, duplicating, off);
  // Only whether each can run is read here, so the parts are named by id.
  const can = (needs: 'make' | 'update' | 'dissolve'): boolean => library && ids.length > 0 && propLibraryWhy(d, c, ids, needs, String) === true;
  return {
    placed,
    overridden,
    revertWhole: placed && !overridden && [...touched.props].some(([key, hit]) => !hit.whole && all[key]!.removed.length > 0),
    library,
    canMake: can('make'),
    canUpdate: can('update'),
    canDissolve: can('dissolve'),
    project: libs.project,
    anyPlaced,
    relocatable: libs.relocatable,
    mixed: dup.props.size > 0 && dup.free,
  };
}

/** Whether state `s` lets Make Local ('placed') or Revert Overrides ('overridden') run: true, or why not. */
export function placedPropWhy(s: Pick<PropMenuState, 'placed' | 'overridden' | 'revertWhole'>, needs: 'placed' | 'overridden'): true | string {
  if (!s.placed) return TEXT.props.needsPlaced;
  if (needs === 'placed' || s.overridden) return true;
  return s.revertWhole ? TEXT.props.selectWholeToRevert : TEXT.props.noOverrides;
}

/**
 * Whether Reload Library ('anyPlaced': the design has placed props) or Relocate Library ('relocatable': a library the
 * design names is missing, outside or another library) can run by state `s`: true, or why not. The page's actions and
 * F3 ask it, and main grays File › Prop Library's entries by the same fields.
 */
export function libraryWhy(s: Partial<Pick<PropMenuState, 'anyPlaced' | 'relocatable'>>, needs: 'anyPlaced' | 'relocatable'): true | string {
  if (needs === 'anyPlaced') return s.anyPlaced ? true : TEXT.props.reloadNeedsPlaced;
  return s.relocatable ? true : TEXT.props.nothingToRelocate;
}
