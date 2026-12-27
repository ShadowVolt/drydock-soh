// SPDX-License-Identifier: MIT
// A problem of the interior in the user's words: core's title with each part number put as what the user calls that part,
// and the room it is in when the title doesn't say. The strip and the Checks tab both say it so, while the game's parts are out of sight.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { InteriorOn } from './index';

/** What the user calls part `id`: its own name, the joint it makes between two rooms, or its kind and the room it is in. */
export function partWords(on: Pick<InteriorOn, 'design' | 'companion'>, id: number, room: string | null, link: string | undefined): string {
  const t = TEXT.interior.problems.parts;
  const named = on.companion.names[String(id)];
  if (named) return named;
  const p = api.getPart(on.design, id);
  const l = link === undefined ? undefined : on.companion.rooms?.links[link];
  if (l && (l.part === id || p?.type === api.PART_TYPES.Door)) {
    const ends = l.ends.map((e) => ('room' in e ? (on.companion.rooms?.rooms[e.room]?.name ?? t.goneRoom) : t.outside));
    return t.joint(l.kind, ends);
  }
  // "Command Station" is "command station" in a sentence, and "FTL" stays as it is.
  const kind = (p && api.PART_REFERENCE[p.type]?.title.replace(/\b[A-Z](?=[a-z])/g, (c) => c.toLowerCase())) || t.thing;
  return room === null ? t.alone(kind) : t.inRoom(kind, room);
}

/** What core calls a part before its number, beside the types' titles (checks/diagnostics_*.rs). */
const CORE_KINDS = ['part', 'mesh part', 'hull door', 'barrier', 'door', 'lift', 'launcher', 'runway', 'void', "captain's berth", "officer's berth", 'walk path', 'ladder path', 'designer station'];
let mentions: RegExp | null = null;
/** A mention of parts in a check's words: "door 12", 'Hull 3 ("Saucer")', "Lifts 3 and 5". A length in feet, a number in a stop's name or a run ("parts 3 to 9") is none. */
function mentioned(): RegExp {
  if (!mentions) {
    // A title as it is, and as the class is named: "Room Void" and "RoomVoid".
    const titles = Object.values(api.PART_REFERENCE).flatMap((r) => [r.title.toLowerCase(), r.title.toLowerCase().replaceAll(' ', '')]);
    const kinds = [...new Set([...titles, ...CORE_KINDS])].sort((a, b) => b.length - a.length).map((k) => k.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
    const one = `\\d+(?: \\("[^"]*"\\))?`;
    mentions = new RegExp(`(?:\\bthe )?\\b(?:${kinds.join('|')})s? ${one}(?:(?:, | and | or )${one})*(?!\\d|\\.\\w|"| ft\\b| to \\d)`, 'gi');
  }
  return mentions;
}

/** `said` with every part it mentions by number called what the user calls it, or what `words` says. A room's own name, such as "Room 3", is left as it is. */
export function inUserWords(on: Pick<InteriorOn, 'design' | 'companion'>, said: string, roomOf: (part: number) => string | null, linkOf: ReadonlyMap<number, string>, words?: (part: number) => string | null): string {
  const roomNames = new Set(Object.values(on.companion.rooms?.rooms ?? {}).map((r) => r.name.toLowerCase()));
  const name = (digits: string, group: string | undefined): string | null => {
    const id = Number(digits);
    if (!api.getPart(on.design, id)) return null;
    if (words) return words(id);
    const called = partWords(on, id, roomOf(id), linkOf.get(id));
    // The name the game's designer gave it stays beside the kind, as it tells one hull from another.
    return group === undefined || on.companion.names[String(id)] ? called : `${called} ("${group}")`;
  };
  const each = /(\d+)(?: \("([^"]*)"\))?/g;
  // A name may go on past what reads as a mention: "Room 2, port".
  const named = (at: number, least: number): boolean => [...roomNames].some((n) => n.length >= least && said.slice(at, at + n.length).toLowerCase() === n && !/\d/.test(said.charAt(at + n.length)));
  return said.replace(mentioned(), (all: string, offset: number) => {
    // A room called "Hull" alone is shorter than "Hull 1", which stays a part.
    if (named(offset, all.length)) return all;
    const at = all.search(/\d/);
    const rest = all.slice(at);
    let known = false;
    const out = rest.replace(each, (m: string, digits: string, group: string | undefined) => {
      const words = name(digits, group);
      known ||= words !== null;
      return words ?? m;
    });
    if (!known) return all;
    // At the start of a later sentence it takes a capital; at the start of the whole, the caller says.
    return /[.!?] $/.test(said.slice(0, offset)) ? out.charAt(0).toUpperCase() + out.slice(1) : out;
  });
}

/** The problem's sentence. `rooms`: the names of those it is about; `roomOf`: the name of the room a part is in; `linkOf`: the joint a part belongs to. */
export function problemSentence(on: Pick<InteriorOn, 'design' | 'companion'>, p: api.Problem, rooms: readonly string[], roomOf: (part: number) => string | null, linkOf: ReadonlyMap<number, string>): string {
  const t = TEXT.interior.problems;
  const name = (id: number): string => partWords(on, id, roomOf(id), linkOf.get(id));
  // The title names sides by their keys, which nobody sees.
  if (p.id === 'room-outgrown' && rooms[0] !== undefined) {
    const walked = p.parts.length > 0 && p.parts.every((id) => api.getPart(on.design, id)?.type === api.PART_TYPES.RoomVoid);
    return walked ? t.outgrownWalked(rooms[0]) : t.outgrown(rooms[0]);
  }
  let said = inUserWords(on, p.title, roomOf, linkOf);
  const first = p.parts[0];
  // After a name and a colon the title's own first letter is small: "Cockpit: a small floor over the room's own".
  const small = said === p.title ? said.replace(/^[A-Z](?=[a-z]* )/, (c) => c.toLowerCase()) : said;
  if (p.id === 'seat-arrival' && first !== undefined) said = t.about(name(first), small);
  else if (rooms.length && !rooms.some((r) => said.includes(r))) said = t.about(rooms[0]!, small);
  return said.charAt(0).toUpperCase() + said.slice(1);
}

/** `said` with what tells a room from its namesakes put after its name: "Bridge seats (port, aft)". */
export function tellingApart(said: string, rooms: readonly { readonly name: string; readonly apart: string | null }[]): string {
  let from = 0;
  for (const r of rooms) {
    if (r.apart === null) continue;
    // Two of one name stand in the sentence in their order.
    const i = said.indexOf(r.name, from) < 0 ? said.indexOf(r.name) : said.indexOf(r.name, from);
    if (i < 0) continue;
    const end = i + r.name.length;
    const word = ` (${r.apart})`;
    said = said.slice(0, end) + word + said.slice(end);
    from = end + word.length;
  }
  return said;
}
