// SPDX-License-Identifier: MIT
// Add › Prop (prop library plan, Task 10): the project's prop library read through main, then its first placeable prop
// placed at once with its box bottom center where a thing stands (the picked room's floor, else the 3D cursor), as Kit Piece places a piece (add-shapes.ts kitPlacement),
// linked unless the panel says Appended, as one undo step (core's placeProps); each row change amends that step (an
// AddRun, add-panel.ts). Room parts take the room picked in the panel, which starts as core's placedRooms gives it (the
// room holding the prop's middle); a door prop has a Front and a Back row in its place, starting as the rooms on each
// side of the placed door, a side with no room as "Keep the library's". Both are worked out on
// the design as it was before the placement, so the prop's own doorway void never counts as a room. A placed door's
// walk path stays out of the generated paths, and core's note says joining it is the user's step.
//
// Prior art: Add › Kit Piece… (its run and panel); Blender's Link/Append dialog and its Link vs Append choice.
import * as api from '@drydock-soh/core/api';
import { libraryFrom } from '../../shared/design-bytes';
import { FURNITURE_REF, LIBRARY_FILE, type DrydockBridge } from '../../shared/ipc';
import { TEXT } from '../../shared/text';
import type { StatusFn } from '../status-message';
import { bareMessage } from '../workspaces';
import { AddRun, type PanelRow, type RunCalls, type RunHost } from '../model/add-panel';
import { partRows } from '../view/part-rows';
import { noAnswer } from '../core-log';

/**
 * The panel's values: the prop by key, linked or appended, and the room groups (null keeps the library's). `chosen`
 * names the room rows the user set in the panel; the others are defaults worked out where the prop stands, so Repeat
 * Last works them out again at the new spot and keeps only the chosen ones.
 */
export type PropValues = {
  readonly prop: string;
  readonly linked: boolean;
  readonly roomGroup: string | null;
  readonly backGroup: string | null;
  readonly chosen?: readonly RoomRow[];
  /** A saved room's left and right change places (core's placing takes a mirrored matrix for one). */
  readonly mirror?: boolean;
  /** Where a click in the view put it; left out, it stands where it was first placed. */
  readonly at?: api.Vec3;
};

/** The room rows: Room (a door prop's Front) and a door prop's Back. */
type RoomRow = 'roomGroup' | 'backGroup';

/** The select value standing for "Keep the library's" (a room group is never empty). */
const KEEP = '';

/** The prop's box bottom center in its own frame. */
const bottomOf = (p: api.PropListing): api.Vec3 => [(p.bounds.min[0] + p.bounds.max[0]) / 2, (p.bounds.min[1] + p.bounds.max[1]) / 2, p.bounds.min[2]];

/** The design's room groups: each Room part's group, once, in part order. */
export function roomGroupsOf(d: api.Design): string[] {
  const out: string[] = [];
  for (const p of partRows(d)) if (p.typeName === 'Room' && p.group && !out.includes(p.group)) out.push(p.group);
  return out;
}

/** What Add › Prop's run shows beside its values: the listing, the rooms, whether the prop is a door's, each row's value. */
export interface PropRunView {
  /** The library's props, as core lists them (a prop with a problem listed too). */
  readonly listing: readonly api.PropListing[];
  /** The design's room groups, as the Room rows list them. */
  readonly roomGroups: readonly string[];
  /** Whether the prop shown holds a door: its rows are Front and Back then. */
  readonly door: boolean;
  /** What the prop shown costs the palette, or null when it can't be placed (the step says why). */
  readonly cost: api.PlacingCost | null;
  /** What row `key` shows: Link as its choice, a room group null as "Keep the library's". */
  shown(key: string): unknown;
}

/** Add › Prop's run: an AddRun placing one prop of a library, with what its rows show. */
export type PropRun = AddRun<PropValues> & PropRunView;

/** Whether `lib` is Drydock's furniture set, whose pieces are placed as plain parts: an update of Drydock never changes a ship. */
export const isFurniture = (lib: api.LibraryInput): boolean => lib.path === TEXT.props.furnitureName;

/** The keys of the library's props that are saved rooms: the list says which they are. */
export function savedRoomKeys(lib: api.LibraryInput): ReadonlySet<string> {
  try {
    return new Set(api.savedRooms(lib.design, lib.companion).map((r) => r.prop));
  } catch (err) {
    noAnswer('the saved rooms of a library', err);
    return new Set();
  }
}

/**
 * Add › Prop's run: the library's placeable props, the first placed at once at `spot` (or `values`' prop, while the
 * library can place it), linked unless the values say Appended. A remembered room the design doesn't have starts at
 * the default again.
 */
export function propRun(host: RunHost & { readonly design: api.Design }, lib: api.LibraryInput, spot: api.Vec3, calls: RunCalls, values?: PropValues): PropRun {
  /** Where it stands now: `spot`, until a click in the view says (row `at`). */
  let at = spot;
  const listing = api.propsIn(lib);
  const plain = isFurniture(lib);
  // The design before the placement: what the rooms are read from.
  const { design, companion } = host;
  const groups = roomGroupsOf(design);
  const savedRooms = savedRoomKeys(lib);
  /** The panel's Mirror counts for a saved room alone: any other prop is placed as it is. */
  let mirrored = false;
  const matrixOf = (key: string, mirror: boolean = mirrored): api.Mat4 => {
    const p = listing.find((x) => x.key === key);
    const b = p ? bottomOf(p) : ([0, 0, 0] as api.Vec3);
    if (!mirror || !savedRooms.has(key)) return api.translation([at[0] - b[0], at[1] - b[1], at[2] - b[2]]);
    // Flipped across the prop's own middle, so that its box's bottom center still lands on the cursor.
    return [-1, 0, 0, at[0] + b[0], 0, 1, 0, at[1] - b[1], 0, 0, 1, at[2] - b[2], 0, 0, 0, 1] as unknown as api.Mat4;
  };
  const rooms = new Map<string, api.PlacedRooms | null>();
  /** The rooms a prop takes where it would stand (core's placedRooms, as every way of placing), once per prop; null when core can't read them. */
  const placedOf = (key: string): api.PlacedRooms | null => {
    if (!rooms.has(key)) {
      let r: api.PlacedRooms | null = null;
      try {
        r = api.placedRooms(design, lib, key, matrixOf(key), companion);
      } catch (err) {
        // A prop core can't read the rooms of (one with a problem, listed and refused under the row): its rows keep the library's.
        noAnswer('the rooms a prop takes', err);
      }
      rooms.set(key, r);
    }
    return rooms.get(key)!;
  };
  /** The place the values say; the rooms there are others. */
  const stand = (v: PropValues): void => {
    const to = v.at ?? spot;
    if (to.every((x, i) => x === at[i])) return;
    at = to;
    rooms.clear();
  };
  const costs = new Map<string, api.PlacingCost | null>();
  /** What a prop costs the palette (core's placingCost), once per prop. */
  const costOf = (key: string): api.PlacingCost | null => {
    if (!costs.has(key)) {
      let c: api.PlacingCost | null = null;
      try {
        c = api.placingCost(design, companion, lib, [key]);
      } catch (err) {
        noAnswer('what a prop costs the palette', err);
      }
      costs.set(key, c);
    }
    return costs.get(key)!;
  };
  const holdsDoor = (key: string): boolean =>
    listing.find((p) => p.key === key)?.partIds.some((id) => partRows(lib.design).some((q) => q.id === id && q.typeName === 'Door')) === true;
  /** A door prop's two rooms where it would stand; null for a prop with no door, or one whose rooms can't be read. */
  const roomsOf = (key: string): api.PlacedRooms | null => (holdsDoor(key) ? placedOf(key) : null);
  /** The room a prop with no door takes where it would stand: the room holding its middle, or null to keep the library's. */
  const roomOf = (key: string): string | null => placedOf(key)?.room ?? null;
  /** The values a prop starts with: a door prop its two rooms (a side with no room keeps the library's group). */
  const fresh = (key: string, linked: boolean, roomGroup: string | null): PropValues => {
    const r = roomsOf(key);
    return r ? { prop: key, linked, roomGroup: r.room, backGroup: r.back } : { prop: key, linked, roomGroup, backGroup: null };
  };
  const known = (g: string | null): boolean => g === null || groups.includes(g);
  const placeable = (key: string): boolean => listing.some((p) => p.key === key && p.problem === null);
  const first = listing.find((p) => p.problem === null)?.key ?? listing[0]?.key ?? '';
  let start: PropValues;
  if (values && placeable(values.prop)) {
    // Repeat Last: the defaults worked out here; a room the user chose stays, while the design still has it.
    const linked = !plain && values.linked;
    const d = fresh(values.prop, linked, roomOf(values.prop));
    const rows: RoomRow[] = roomsOf(values.prop) !== null ? ['roomGroup', 'backGroup'] : ['roomGroup'];
    const chosen = rows.filter((k) => values.chosen?.includes(k) === true && known(values[k]));
    const pick = (k: RoomRow): string | null => (chosen.includes(k) ? values[k] : d[k]);
    start = { ...(values.mirror === undefined ? {} : { mirror: values.mirror }), prop: values.prop, linked, roomGroup: pick('roomGroup'), backGroup: rows.includes('backGroup') ? pick('backGroup') : null, ...(chosen.length ? { chosen } : {}) };
  } else start = fresh(first, !plain, roomOf(first));
  const run = new AddRun<PropValues>(
    host,
    {
      label: (v) => (v.linked || plain ? TEXT.props.place : TEXT.props.append),
      edits: (v) => {
        stand(v);
        const door = roomsOf(v.prop) !== null;
        mirrored = v.mirror === true;
        const placement = { prop: v.prop, matrix: matrixOf(v.prop), roomGroup: v.roomGroup, ...(door ? { backGroup: v.backGroup } : {}) };
        return api.handEdits([api.placeProps(lib, [placement], v.linked)], host.companion);
      },
      adjust: (v, key, value) => {
        if (key === 'at') {
          // Its rooms are those of the new place, but for a row the user chose.
          const next: PropValues = { ...v, at: value as api.Vec3 };
          stand(next);
          const there = fresh(v.prop, v.linked, roomOf(v.prop));
          const kept = (k: RoomRow): string | null => (v.chosen?.includes(k) ? v[k] : there[k]);
          return { ...next, roomGroup: kept('roomGroup'), backGroup: kept('backGroup') };
        }
        const stays = v.at ? { at: v.at } : {};
        if (key === 'link') return { ...v, linked: value === 'linked' };
        if (key === 'mirror') return { ...v, mirror: value === 'mirrored' };
        if (key === 'roomGroup' || key === 'backGroup') {
          const chosen: RoomRow[] = [...(v.chosen ?? []).filter((k) => k !== key), key];
          return { ...v, [key]: value === KEEP || value === null ? null : String(value), chosen };
        }
        if (key !== 'prop') return v;
        const next = String(value);
        // A door prop's rooms are worked out again for it; going back from one, the room holding the new prop's middle.
        // A plain prop after a plain prop keeps the Room row only when the user chose it; else the room holding the new
        // prop's middle, as every way of placing gives it (placedRooms).
        if (roomsOf(next) !== null) return { ...fresh(next, v.linked, v.roomGroup), ...stays };
        if (roomsOf(v.prop) !== null) return { ...stays, prop: next, linked: v.linked, roomGroup: roomOf(next), backGroup: null };
        const kept = (v.chosen ?? []).filter((k) => k === 'roomGroup');
        return { ...stays, prop: next, linked: v.linked, roomGroup: kept.length ? v.roomGroup : roomOf(next), backGroup: null, ...(kept.length ? { chosen: kept } : {}) };
      },
      check: (v, key) => {
        if (key !== 'prop') return null;
        const p = listing.find((x) => x.key === v.prop);
        return p?.problem ? () => TEXT.props.cantPlace(p.name, p.problem!) : null;
      },
    },
    start,
    calls,
  );
  const view: PropRunView = {
    listing,
    roomGroups: groups,
    get door() {
      return roomsOf(run.values.prop) !== null;
    },
    get cost() {
      return costOf(run.values.prop);
    },
    shown(key: string): unknown {
      const v = run.values;
      if (key === 'link') return v.linked ? 'linked' : 'appended';
      if (key === 'mirror') return v.mirror === true ? 'mirrored' : 'asSaved';
      if (key === 'roomGroup' || key === 'backGroup') return v[key] ?? KEEP;
      return (v as Record<string, unknown>)[key];
    },
  };
  return Object.defineProperties(run, Object.getOwnPropertyDescriptors(view)) as PropRun;
}

/** The Palette row: slots and new pictures in the line, memory and what sharing saves in its tooltip. */
function paletteRow(c: api.PlacingCost): PanelRow {
  const P = TEXT.props.palette;
  const mb = (bytes: number): string => `${(bytes / 1e6).toFixed(1)} MB`;
  const saved = c.slots.apart - c.slots.after;
  const tip = [P.tip, `${P.memory(mb(c.bytes.before), mb(c.bytes.after))}.`, ...(saved > 0 ? [P.saved(saved)] : []), ...(c.allPacked ? [P.allPacked] : [])];
  return { key: 'palette', label: P.name, tip: tip.join('\n'), kind: 'line', text: `${c.new > 0 ? P.pictures(c.new, c.had) : P.nothingNew}. ${P.slots(c.slots.before, c.slots.after)}.` };
}

/**
 * Rows: Prop (select, by name; a prop with a problem listed, its choice refused under the row), Link (Linked or
 * Appended; left out for the furniture set, `plain`), Palette (what it costs, a line; left out when that isn't known), Room (the design's room groups, then "Keep the library's"); for a door prop, Front and Back in its place.
 */
export function propRows(listing: readonly api.PropListing[], roomGroups: readonly string[], door: boolean, rooms: ReadonlySet<string> = new Set(), current?: string, cost: api.PlacingCost | null = null, plain = false): PanelRow[] {
  const P = TEXT.props;
  const groups = [...roomGroups.map((g) => [g, g] as const), [KEEP, P.keepLibrary] as const];
  const room = (key: 'roomGroup' | 'backGroup', label: string, tip: string): PanelRow => ({ key, label, tip, kind: 'select', options: groups });
  return [
    { key: 'prop', label: P.prop, tip: P.propTip, kind: 'select', options: listing.map((p) => [p.key, rooms.has(p.key) ? TEXT.props.savedRoom(p.name) : p.name] as const) },
    ...(plain ? [] : [{ key: 'link', label: P.link, tip: P.linkTip, kind: 'choice' as const, options: [['linked', P.linked], ['appended', P.appended]] as const }]),
    ...(door ? [room('roomGroup', P.front, P.frontTip), room('backGroup', P.back, P.backTip)] : [room('roomGroup', P.room, P.roomTip)]),
    ...(current !== undefined && rooms.has(current) ? [{ key: 'mirror', label: P.mirror, tip: P.mirrorTip, kind: 'choice' as const, options: [['asSaved', P.asSaved], ['mirrored', P.mirrored]] as const }] : []),
    ...(cost ? [paletteRow(cost)] : []),
  ];
}

/** A library with props to place. */
export interface PlaceableLibrary {
  readonly lib: api.LibraryInput;
  readonly listing: readonly api.PropListing[];
  /** The library's tab has changes not saved yet, so the list is the file as saved. */
  readonly note: string | null;
}

/** Why there is nothing to place, in one line, and what mends it. */
export interface LibraryBlock {
  readonly why: string;
  readonly mend: 'folder' | 'make' | 'open';
}

/**
 * Reads the project's prop library for Add › Prop, as main gives it (readLibrary with no ref), and lists its props, or
 * says what stands in the way. Nothing is made or changed. `furniture`: Drydock's furniture set instead, which needs no
 * project.
 */
export async function readPropLibrary(bridge: Pick<DrydockBridge, 'readLibrary'>, furniture = false): Promise<PlaceableLibrary | { readonly blocked: LibraryBlock }> {
  const blocked = (why: string, mend: LibraryBlock['mend'] = 'open') => ({ blocked: { why, mend } });
  const r = await bridge.readLibrary(furniture ? FURNITURE_REF : null);
  if (!r.ok && furniture) return blocked(TEXT.props.why.unreadable(TEXT.props.furnitureName, r.detail ?? ''));
  if (!r.ok) {
    const W = TEXT.props.why;
    switch (r.reason) {
      case 'none':
        return blocked(TEXT.props.noLibrary, 'make');
      case 'noProject':
        return blocked(TEXT.props.noProject, 'folder');
      case 'unreadable':
        return blocked(W.unreadable(LIBRARY_FILE, r.detail ?? ''));
      default:
        return blocked(W[r.reason](LIBRARY_FILE));
    }
  }
  let lib: api.LibraryInput;
  let listing: readonly api.PropListing[];
  try {
    lib = libraryFrom(r.bytes, r.companionText, r.ref, r);
    // Its sheets come whole, so that however many pieces are placed they stay the same two (core's LibraryInput.whole).
    if (furniture) lib = { ...lib, path: TEXT.props.furnitureName, whole: true };
    listing = api.libraryOf(lib.companion) === null ? [] : api.propsIn(lib);
  } catch (err) {
    return blocked(TEXT.props.why.unreadable(r.ref, bareMessage(err instanceof Error ? err.message : String(err))));
  }
  if (!listing.some((p) => p.problem === null)) return blocked(TEXT.props.noPlaceable);
  return { lib, listing, note: r.unsaved ? TEXT.props.libraryUnsaved : null };
}

/** Makes the project's prop library; main asks first, so Cancel changes nothing. The status line says the next step. */
export async function makeLibrary(bridge: Pick<DrydockBridge, 'createLibrary'>, status: StatusFn): Promise<void> {
  const made = await bridge.createLibrary();
  if (made.ok) status(TEXT.props.createdNext, 'note');
  else if (made.reason !== 'cancelled') status(made.reason === 'noProject' ? TEXT.props.noProject : made.reason, 'problem');
}

/** A button of the prop panel. It never takes the focus, so the keys stay with the view. */
export function propButton(label: string, run: () => void): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.className = 'primary';
  b.textContent = label;
  b.addEventListener('mousedown', (e) => e.preventDefault());
  b.addEventListener('click', run);
  return b;
}

/** The prop panel where there is no list: a line and the button that leads on. */
export function propNotice(title: string, line: string, button: HTMLButtonElement): HTMLElement {
  const el = document.createElement('div');
  el.id = 'tool-panel';
  el.dataset.panel = 'prop';
  const head = document.createElement('div');
  head.className = 'tool-title';
  head.textContent = title;
  const why = document.createElement('p');
  why.className = 'msg note';
  why.textContent = line;
  el.append(head, why, button);
  return el;
}
