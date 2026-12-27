// SPDX-License-Identifier: MIT
// Room on the palette, for Claude: an edit refused for want of slots says what could make room and what it costs (core's
// roomOffers), and the tools that bring textures take the offers the user agreed to in `make_room`. The session puts
// clearSlots in front of the edits, so the room and the edit are one undo step.
import { clearSlots, roomOffers, type Companion, type Design, type Edit, type RoomOffer } from '@drydock-soh/core/api';
import { ToolRefused, type JsonSchema, type ToolDef } from './tool';

/** The tools whose edits can be refused for want of slots. test/make-room.test.ts holds each to be a tool. */
export const ROOM_TAKERS: readonly string[] = Object.freeze([
  'add_lettering', 'add_panel_lines', 'add_screen', 'apply_edits', 'apply_texture', 'atlas_textures', 'auto_u_v', 'commit_all_textures', 'copy_parts_to_point', 'draw_picture', 'map_to_strip', 'pack_islands', 'place_decal', 'place_kit', 'place_prop', 'place_saved_room',
  'reload_library', 'replace_texture_image', 'revert_prop_overrides', 'save_room_to_library', 'set_lettering', 'start_texture_layers', 'unwrap',
]);

const FIELD: JsonSchema = { type: 'array', items: { type: 'string' }, description: 'offers for room on the palette that a refusal of this call named, once the user agreed' };

/** The most offers of one refusal besides those that are enough. */
const MOST_OTHERS = 8;

const kb = (n: number): string => `${n < 0 ? '-' : '+'}${Math.abs(n) < 999_500 ? `${Math.max(1, Math.round(Math.abs(n) / 1000))} KB` : `${(Math.abs(n) / 1e6).toFixed(1)} MB`}`;

function offerLine(o: RoomOffer): string {
  const names = o.textures.join(', ');
  const cost = `${kb(o.bytes)} memory, ${kb(o.fileBytes)} in the file`;
  const size = o.size ? `${o.size[0]} x ${o.size[1]} px` : '';
  const what = {
    unpin: `unpin slot ${o.slot}${names ? ` (${names})` : ''}${o.faces ? '' : ', which no face uses'}; costs nothing`,
    repeat: `${names} stops repeating and becomes one picture of ${size} on a sheet; ${cost}`,
    library: `the game's texture ${names} is copied into the ship as a picture of ${size} on a sheet, with its license notice; ${cost}`,
    smaller: `${names} goes from ${o.was?.join(' x ')} to ${size} and loses detail; ${cost}`,
  }[o.step];
  return `- ${o.name}: ${what}${o.step !== 'unpin' && o.pinned ? `; unpins slot ${o.slot}` : ''}${o.props ? '; its faces on placed props count as painted here from then on' : ''}`;
}

/** The refusal `e` of `edits` with what could make room; `e` itself when it isn't one for want of slots. */
export function withOffers(e: unknown, design: Design, companion: Companion, edits: readonly Edit[]): unknown {
  if (!(e instanceof Error) || !(e as { noRoom?: number }).noRoom) return e;
  const found = roomOffers(design, companion, edits);
  if (found === null) return e;
  if (found.enough === null) {
    const gives = found.gives.map((g) => `${{ unpin: 'unpinning', repeat: 'drawing out repeating images', library: "copying the game's textures in", smaller: 'smaller pictures' }[g.step]} frees ${g.slots}`);
    return new ToolRefused(`${e.message}\nNothing Drydock could change makes enough room${gives.length ? ` (slots: ${gives.join('; ')})` : ''}. Use fewer textures that repeat.`);
  }
  const enough = new Set(found.enough);
  const others = found.offers.filter((o) => !enough.has(o.name));
  const left = others.length - MOST_OTHERS;
  return new ToolRefused([
    e.message,
    `Ask the user which of these may be done, then send the same call with make_room. The cheapest that is enough: make_room: ${JSON.stringify(found.enough)}`,
    ...found.offers.filter((o) => enough.has(o.name)).map(offerLine),
    ...(others.length ? ['Others:', ...others.slice(0, MOST_OTHERS).map(offerLine), ...(left > 0 ? [`and ${left} more`] : [])] : []),
  ].join('\n'));
}

/** `edits` after the room for them, where a call named offers. */
export const afterRoom = (names: readonly string[], edits: Edit[]): Edit[] => (names.length ? [clearSlots(names), ...edits] : edits);

/** `t` with the field make_room, which the session holds while the call runs; a tool that brings no textures as it is. */
export function takingRoom(t: ToolDef): ToolDef {
  if (!ROOM_TAKERS.includes(t.name)) return t;
  return {
    ...t,
    inputSchema: { ...t.inputSchema, properties: { ...t.inputSchema.properties, make_room: FIELD } },
    async handler(s, input) {
      if (input === null || typeof input !== 'object' || !('make_room' in input)) return t.handler(s, input);
      const { make_room: names, ...rest } = input as { make_room?: unknown };
      if (names !== null && names !== undefined && !(Array.isArray(names) && names.every((n) => typeof n === 'string'))) throw new ToolRefused(`${t.name}: make_room must be a list of offers by name, as a refusal gave them`);
      s.makeRoom = (names as string[] | null | undefined) ?? [];
      try {
        return await t.handler(s, rest);
      } finally {
        s.makeRoom = [];
      }
    },
  };
}
