// SPDX-License-Identifier: MIT
// The right click over a thing of a room: first every pull there is of it, in words, each the same pullRoom with its length typed in the menu's own field; then what can be
// put there, and what is done with the whole room. What follows from the list of actions comes from shared/interior-menu.ts as before.
import { hallTools } from '../hall/hall-pane';
import { pickedRun } from '../corridor-tool';
import * as api from '@drydock-soh/core/api';
import { levelView } from '../look/level-view';
import { FEET_PER_METER } from '../../../shared/grid-snap';
import type { RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import type { AddedEntry } from '../../frame/right-click';
import { formatLength, parseLength } from '../../units';
import type { InteriorDeps, Px } from '../deps';
import { cross, plus } from '../draw';
import { commitRooms, inTurn } from '../room-edits';
import type { ToolId } from '../state';
import type { InteriorTool } from '../tools';
import { roomOfGrab } from './held';
import { refsOf, roomAround, upsideDown } from './rooms-place';
import { hullHas } from './rooms-session';
import { again } from './under';

type PullWord = keyof typeof TEXT.interior.hands.menu.pull;

/** One pull that can be asked for in words: what is made of the thing, by which amount. */
export interface PullEntry {
  readonly as: api.As;
  /** Its words in TEXT.interior.hands.menu.pull; one thing can have two pulls that make the same. */
  readonly word: PullWord;
  /** What the field asks for: a length, or a turn in degrees; null: nothing is asked. */
  readonly asks: 'length' | 'degrees' | null;
  /** The pull by that amount, from the thing's own directions. */
  to(g: api.Grab, amount: number): api.PullTo;
  /** All of the wall is meant. */
  readonly whole?: boolean;
  /** The amount that stands in the field first; left out, a step of three feet or a meter, or 90 degrees. */
  first?(g: api.Grab): number;
  /** Which of the kind it is for; left out, all. */
  readonly of?: RegExp;
}

const along = (v: api.Vec3, ft: number): api.Vec3 => plus([0, 0, 0], v, ft);
const wide = (g: api.Grab): number => Math.max(1, g.stretch[1] - g.stretch[0]);
/** The way out of an opening's middle at each side of its rim, seen from inside the room. */
const RIM: Readonly<Record<string, (g: api.Grab) => api.Vec3>> = { top: (g) => g.up, bottom: (g) => along(g.up, -1), left: (g) => cross(g.up, g.out), right: (g) => cross(g.out, g.up) };
const sideOf = (g: api.Grab): string => g.of.slice(g.of.lastIndexOf('.') + 1);
const rimOut = (g: api.Grab): api.Vec3 => RIM[sideOf(g)]?.(g) ?? g.up;
/** Along the wall for the head and the foot, up and down for the two sides. */
const rimAlong = (g: api.Grab): api.Vec3 => (['left', 'right'].includes(sideOf(g)) ? g.up : cross(g.out, g.up));

const FLOOR = /\/floor$/;
const CEILING = /\/ceiling$/;

/** The pulls of each thing, as the plan's tables of Tasks 5 and 6 have them. A stretch's end changes nothing of the ship, so it has none. */
export const PULLS: Readonly<Partial<Record<api.Held, readonly PullEntry[]>>> = {
  wall: [
    { as: 'bay', word: 'bay', asks: 'length', to: (g, ft) => ({ by: along(g.out, ft), as: 'bay' }), first: (g) => wide(g) / 2 },
    { as: 'hallway', word: 'hallway', asks: 'length', to: (g, ft) => ({ by: along(g.out, ft), as: 'hallway' }), first: (g) => wide(g) * 2 },
    { as: 'ledge', word: 'ledge', asks: 'length', to: (g, ft) => ({ by: along(g.out, -ft), as: 'ledge' }) },
    { as: 'platform', word: 'platform', asks: 'length', to: (g, ft) => ({ by: along(g.out, -ft), as: 'platform' }) },
    { as: 'wall', word: 'wall', asks: 'length', whole: true, to: (g, ft) => ({ by: along(g.out, ft), as: 'wall' }) },
  ],
  floor: [
    { as: 'height', word: 'floorHeight', asks: 'length', to: (g, ft) => ({ by: along(g.up, ft), as: 'height' }) },
    { as: 'tiers', word: 'tiers', asks: null, to: () => ({ as: 'tiers' }) },
    { as: 'stairs', word: 'stairs', asks: null, to: () => ({ as: 'stairs' }) },
  ],
  ceiling: [{ as: 'height', word: 'height', asks: 'length', to: (g, ft) => ({ by: along(g.up, ft), as: 'height' }) }],
  edge: [
    { as: 'slope', word: 'slope', asks: 'length', of: FLOOR, to: (g, ft) => ({ by: along(g.up, ft), as: 'slope' }) },
    { as: 'height', word: 'height', asks: 'length', of: CEILING, to: (g, ft) => ({ by: along(g.up, ft), as: 'height' }) },
    { as: 'slope', word: 'slopeCeiling', asks: 'length', of: CEILING, to: (g, ft) => ({ by: along(g.up, ft), as: 'slope' }) },
    { as: 'wall', word: 'wall', asks: 'length', to: (g, ft) => ({ by: along(g.out, ft), as: 'wall' }) },
    { as: 'ledge', word: 'deeper', asks: 'length', of: FLOOR, to: (g, ft) => ({ by: along(g.out, ft), as: 'ledge' }) },
    { as: 'stairs', word: 'stairs', asks: null, of: FLOOR, to: (g) => ({ by: along(g.up, -1), as: 'stairs' }) },
  ],
  break: [{ as: 'slope', word: 'landing', asks: 'length', to: (g, ft) => ({ by: along(g.out, ft), as: 'slope' }) }, { as: 'slope', word: 'slope', asks: 'length', to: (g, ft) => ({ by: along(g.up, ft), as: 'slope' }) }],
  end: [
    { as: 'longer', word: 'longer', asks: 'length', to: (g, ft) => ({ by: along(g.out, ft), as: 'longer' }) },
    { as: 'longer', word: 'climb', asks: 'length', to: (g, ft) => ({ by: along(g.up, ft), as: 'longer' }) },
    { as: 'twist', word: 'twist', asks: 'degrees', to: (_g, deg) => ({ turnDeg: deg, as: 'twist' }) },
    { as: 'closed', word: 'closed', asks: null, to: () => ({ as: 'closed' }) },
  ],
  post: [{ as: 'room', word: 'room', asks: 'length', to: (g, ft) => ({ by: along(g.out, ft), as: 'room' }) }],
  rim: [
    { as: 'opening', word: 'opening', asks: 'length', to: (g, ft) => ({ by: along(rimOut(g), ft), as: 'opening' }) },
    { as: 'opening', word: 'slide', asks: 'length', to: (g, ft) => ({ by: along(rimAlong(g), ft), as: 'opening' }) },
  ],
  sill: [
    { as: 'balcony', word: 'balcony', asks: 'length', to: (g, ft) => ({ by: along(g.out, ft), as: 'balcony' }) },
    { as: 'opening', word: 'opening', asks: 'length', to: (g, ft) => ({ by: along(g.up, -ft), as: 'opening' }) },
  ],
  middle: [
    { as: 'bend', word: 'bendSide', asks: 'degrees', to: (_g, deg) => ({ bendDeg: [deg, 0], as: 'bend' }) },
    { as: 'bend', word: 'bendUp', asks: 'degrees', to: (_g, deg) => ({ bendDeg: [0, deg], as: 'bend' }) },
    { as: 'closed', word: 'closed', asks: null, to: () => ({ bendDeg: [0, 360], as: 'closed' }) },
  ],
};

/** A degree as it is typed: a number, with or without its sign. */
const degreesOf = (text: string): number | null => {
  const n = Number(text.replace('°', '').trim());
  return text.trim() !== '' && Number.isFinite(n) ? n : null;
};

/** The entries over a thing of a room, in front of the room's own. */
export function thingEntries(d: InteriorDeps, g: api.Grab): readonly AddedEntry[] {
  const t = TEXT.interior.hands.menu;
  const units = d.ctx.units();
  const host = d.host();
  return (PULLS[g.held] ?? []).flatMap((e): AddedEntry[] => {
    if (e.of && !e.of.test(g.of)) return [];
    const grab = e.whole && !g.whole ? (again(d, g, { whole: true }) ?? { ...g, whole: true }) : g;
    const first = e.asks === 'degrees' ? 90 : (e.first?.(grab) ?? (units === 'm' ? FEET_PER_METER : 3));
    let why: string | null = null;
    try {
      const m = api.pullMeans(host.design, host.companion, grab, e.to(grab, first));
      // What the thing can't be at all isn't offered; what only this length refuses is, since another may do.
      if (m.what !== e.as) return [];
      if (e.asks === null) why = m.why;
    } catch (x) {
      console.warn('what a pull means could not be told', x);
      return [];
    }
    return [{
      id: `pull.${e.word}`,
      label: t.pull[e.word],
      enabled: why === null,
      ...(why === null ? {} : { why }),
      ...(e.asks === null ? {} : { field: { value: e.asks === 'degrees' ? TEXT.interior.hands.degrees(String(first)) : formatLength(first, units), tip: e.asks === 'degrees' ? t.angle : t.length } }),
      run: (_px, typed) => {
        const read = e.asks === null ? first : typed === undefined ? first : e.asks === 'degrees' ? degreesOf(typed) : parseLength(typed, units);
        if (read === null || d.host() !== host) return void d.ctx.status(e.asks === 'degrees' ? t.angle : t.length, 'warning');
        // It is the picked thing that is pulled, as from the card.
        d.state.pickRooms([roomOfGrab(grab)]);
        d.held.pick(grab);
        void d.pull(e.to(grab, read));
      },
    }];
  });
}

/** What the session lends the menu: the tool that is open, to click in its place. */
export interface MenuHere {
  tool(): InteriorTool | null;
}

/** Room-level actions shared between the right-click menu and the room card's More… button. */
export function roomMoreEntries(d: InteriorDeps): readonly AddedEntry[] {
  const t = TEXT.interior.hands.menu;
  const { state, ctx } = d;
  const { mode } = ctx.view;
  const act = (id: Parameters<typeof ctx.actions.run>[0], label: string, o: { readonly at?: boolean; readonly separator?: boolean } = {}): AddedEntry[] => {
    const can = ctx.actions.available(id, mode);
    if (can === null) return [];
    return [{ id, label, enabled: can === true, ...(typeof can === 'string' ? { why: can } : {}), ...(o.separator ? { separator: true } : {}), run: (px) => void ctx.actions.run(id, mode, o.at ? px : undefined) }];
  };
  const [room, more] = state.rooms;
  const over = upsideDown(d, state.rooms);
  const ofHull = state.rooms.some((r) => hullHas(d, r));
  const outer = room !== undefined && more === undefined ? roomAround(d, room) : null;
  return [
    ...act('object.duplicate', t.duplicate),
    ...act('object.duplicateLinked', t.linked),
    ...(linked(d).length ? act('object.unlink', t.unlink) : []),
    ...(over ? [{ id: 'turnOver', label: t.turnOver, enabled: !ofHull, ...(ofHull ? { why: TEXT.interior.hands.hullTurns } : {}), run: () => void turnOver(d) }] : []),
    ...(outer === null ? [] : [{ id: 'cutOut', label: t.cutOut, enabled: true, run: () => void cutOut(d, room!, outer) }]),
    ...act('interior.row', t.row),
    ...act('interior.ring', t.ring),
    ...act('object.group', t.group, { at: true }),
  ];
}

/** What can be put at the place that was clicked, and what is done with the picked rooms that the list of actions hasn't. */
export function roomEntries(d: InteriorDeps, here: MenuHere): readonly AddedEntry[] {
  const t = TEXT.interior.hands.menu;
  const { state, ctx } = d;
  const { mode } = ctx.view;
  const act = (id: Parameters<typeof ctx.actions.run>[0], label: string, o: { readonly at?: boolean; readonly separator?: boolean } = {}): AddedEntry[] => {
    const can = ctx.actions.available(id, mode);
    if (can === null) return [];
    return [{ id, label, enabled: can === true, ...(typeof can === 'string' ? { why: can } : {}), ...(o.separator ? { separator: true } : {}), run: (px) => void ctx.actions.run(id, mode, o.at ? px : undefined) }];
  };
  /**
   * The tool opens and has the click that opened the menu: what it makes stands there. A door is only shown there, as there are several to choose from: the next click puts
   * it in.
   */
  const put = (id: ToolId & ('door' | 'window' | 'opening'), separator = false): AddedEntry => ({
    id: `put.${id}`, label: t[id], enabled: true, ...(separator ? { separator } : {}),
    run: (px) => {
      state.openTool(id);
      const tool = here.tool();
      tool?.hover?.(px);
      if (id !== 'door') tool?.click?.(px, { ctrl: false, shift: false });
    },
  });
  return [
    put('door', true), put('window'), put('opening'), ...act('view.standHere', t.stand, { at: true }),
    ...(levelView(d)?.up ? [{ id: 'levelView', label: levelView(d)!.on ? t.levelOff : TEXT.interior.room.level, enabled: true, run: () => levelView(d)?.toggle() }] : []),
    ...(pickedRun(d) ? [{ id: 'crossSections', label: TEXT.interior.hallShape.open, enabled: true, run: () => hallTools(d.ctx)?.toggle() }] : []),
    ...act('mode.toggle', t.edit, { separator: true }), ...act('transform.move', t.pull.move),
    ...roomMoreEntries(d),
  ];
}

/** The picked rooms that have linked copies. */
export function linked(d: InteriorDeps): readonly RoomId[] {
  const { companion } = d.host();
  return d.state.rooms.filter((r) => Object.hasOwn(companion.rooms?.rooms ?? {}, r) && api.linkedWith(companion, r).length > 0);
}

/** The picked rooms by half a turn, where they stand. */
function turnOver(d: InteriorDeps): Promise<boolean> {
  return inTurn(d, async () => {
    const { rooms } = d.state;
    const m = upsideDown(d, rooms);
    return m !== null && commitRooms(d, TEXT.interior.hands.label.turn(rooms.length), rooms, [api.moveRooms(refsOf(rooms), m)]);
  });
}

function cutOut(d: InteriorDeps, inner: RoomId, outer: RoomId): Promise<boolean> {
  const [a, b] = refsOf([inner, outer]);
  return commitRooms(d, TEXT.interior.hands.label.cutOut, [inner, outer], [api.keepInside(a!, b!)]);
}

/** The right click with no part picked: over a thing of a room its pulls and the room's own entries, with that room picked; elsewhere null, and what can be made here is offered. */
export function handEntries(d: InteriorDeps, px: Px, here: MenuHere, look: (px: Px) => { readonly room: RoomId; readonly grab: api.Grab | null } | null): readonly AddedEntry[] | null {
  const { state } = d;
  const at = look(px);
  if (at && !state.rooms.includes(at.room)) state.pickRooms([at.room]);
  if (!state.rooms.length) return null;
  return [...(at?.grab && state.rooms.length === 1 ? thingEntries(d, at.grab) : []), ...roomEntries(d, here)];
}
