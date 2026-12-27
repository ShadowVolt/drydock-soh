// SPDX-License-Identifier: MIT
// Claude's tools for what stands in rooms: arrange_contents (a row, a ring, a mirror, align, space) and room_cost.
// place_on is the edit's own tool (edits.ts); save_room and place_room are in props.ts, with the library they read.
import { alignContents, arrayContents, mirrorContents, roomCosts, spaceContents, type ContentsFrame, type Edit, type RoomCost, type Vec3 } from '@drydock-soh/core/api';
import type { ToolDef } from '../tool';
import { asKept, at3, fitted, num, pairOf, plural, POINT, refuse, roomNamed, roomsOf, roomStep, roomTool } from './room-tool';

const AXIS = "the room's axes: x across, y forward, z up (align, space; mirror takes x or y)";

const arrangeContents = roomTool(
  'arrange_in_room',
  "Copies or lines up things that stand in a room, one undo step. row: count copies, the original among them, each step [x, y, z] ft from the last in the room's axes; with wall, along that wall (x right as you face it, y into it). ring: count copies round the point through. mirror: flips the things across the middle of room, no copy. align: to the low ends, middles or high ends of the first part, which stays. space: equal gaps, or gap_ft with the first part staying. place_on puts things on a floor, wall or ceiling.",
  {
    parts: { type: 'array', required: true, items: { type: 'integer' }, description: 'part ids; each brings its prop, station set and what is attached. The first stays for align and a set gap' },
    how: { type: 'string', required: true, description: 'what to do', schema: { type: 'string', enum: ['row', 'ring', 'mirror', 'align', 'space'] } },
    count: { type: 'integer', description: 'row, ring: how many, counting the original' },
    step: { type: 'array', description: 'row', schema: POINT },
    wall: { type: 'object', description: 'row: the wall it runs along', schema: { type: 'object', properties: { room: { type: 'string' }, side: { type: 'string', description: "a wall's key, such as 'p1.3'" } }, required: ['room', 'side'], additionalProperties: false } },
    through: { type: 'array', description: "ring: its middle, in the ship", schema: POINT },
    sweep_deg: { type: 'number', description: 'ring: part of a circle; 360 when left out' },
    room: { type: 'string', description: 'mirror: the room' },
    axis: { type: 'string', description: AXIS, schema: { type: 'string', enum: ['x', 'y', 'z'] } },
    to: { type: 'string', description: 'align', schema: { type: 'string', enum: ['min', 'mid', 'max'] } },
    gap_ft: { type: 'number', description: 'space: every gap this long' },
    frame: { type: 'string', description: "'ship' for the ship's axes", schema: { type: 'string', enum: ['room', 'ship'] } },
  },
  async (s, v) => {
    const tool = 'arrange_in_room';
    const ids = v.parts as number[];
    const frame = (v.frame ?? 'room') as ContentsFrame;
    const need = <T>(x: T | undefined, name: string): T => (x === undefined ? refuse(tool, `${String(v.how)} needs ${name}.`) : x);
    const ref = (name: string): { row: { name: string }; key: string } => {
      const live = pairOf(s, tool);
      const { row } = roomNamed(tool, live.design, live.companion, name);
      return { row, key: row.key ?? refuse(tool, `${row.name} was made outside Drydock. Take it over with take_over_room first.`) };
    };
    let edit: Edit;
    switch (v.how) {
      case 'row': {
        const wall = v.wall as { room: string; side: string } | undefined;
        const line = { count: need(v.count, 'count'), step: at3(need(v.step, 'step')) };
        edit = arrayContents(ids, { line, frame, ...(wall ? { along: { room: ref(wall.room).key, side: wall.side } } : {}) });
        break;
      }
      case 'ring':
        edit = arrayContents(ids, { radial: { count: need(v.count, 'count'), through: at3(need(v.through, 'through')), ...(v.sweep_deg === undefined ? {} : { sweepDeg: v.sweep_deg }) }, frame });
        break;
      case 'mirror': {
        const axis = need(v.axis, 'axis') as 'x' | 'y' | 'z';
        if (axis === 'z') refuse(tool, 'mirror takes axis x or y.');
        edit = mirrorContents(ids, { room: ref(need(v.room, 'room')).key, axis: axis as 'x' | 'y' });
        break;
      }
      case 'align':
        edit = alignContents(ids, need(v.axis, 'axis') as 'x', need(v.to, 'to') as 'mid', ids[0]!, frame);
        break;
      default:
        edit = spaceContents(ids, need(v.axis, 'axis') as 'x', { frame, ...(v.gap_ft === undefined ? {} : { gapFt: v.gap_ft }) });
    }
    const label = { row: 'Row of copies', ring: 'Ring of copies', mirror: 'Mirror', align: 'Align', space: 'Space evenly' }[v.how as 'row'];
    return roomStep(s, tool, label, [edit], () => `${label}: done for ${plural(ids.length, 'part')} and what goes with them.`);
  },
);

const percent = (share: number): string => `${num(share * 100)}%`;
const bytes = (n: number): string => `${num(n / 1000)} KB`;
const costLine = (name: string, c: RoomCost): string => `${name}: ${bytes(c.bytes)} (${percent(c.share)} of the limit), ${c.triangles} triangles, hidden parts ${c.hidden.parts}, drawn ${c.drawnTimes}x.`;

const roomCost = roomTool(
  'room_cost',
  "What rooms take of the game's memory limit: bytes, share, triangles, hidden parts and how often the game draws what stands in them; for one room its images too, with how many other rooms share each. Changes nothing.",
  { room: { type: 'string', description: "one room's name; left out, every room, the dearest first" } },
  async (s, v) => {
    const tool = 'room_cost';
    const live = pairOf(s, tool);
    if (v.room !== undefined) {
      const { row } = roomNamed(tool, live.design, live.companion, v.room);
      const pair = asKept(live, row);
      const c = roomCosts(pair.design, pair.companion).find((x) => x.room === pair.key) ?? refuse(tool, `no cost is known for ${row.name}.`);
      return { text: fitted([costLine(row.name, c), ...c.images.map((i) => `Image ${i.slot}: ${bytes(i.bytes)}, shared with ${plural(i.sharedWith, 'other room')}.`)], '') };
    }
    const names = new Map(roomsOf(live.design, live.companion).flatMap((r) => (r.key === null ? [] : [[r.key, r.name] as const])));
    const all = [...roomCosts(live.design, live.companion)].sort((a, b) => b.bytes - a.bytes);
    const lines = all.map((c) => (c.room === null ? costLine('The rest of the ship', c) : costLine(names.get(c.room) ?? c.room, c)));
    return { text: fitted(lines.length ? lines : ['No rooms are kept by Drydock yet.'], 'ask for one by name') };
  },
);

export const contentsTools: readonly ToolDef[] = Object.freeze([arrangeContents, roomCost]);
