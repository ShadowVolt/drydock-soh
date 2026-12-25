// SPDX-License-Identifier: MIT
// Where the one who works a station is, and what is wrong with the place: core's crew spots and its notes on operators.
import * as api from '@drydock-soh/core/api';
import type { OperatorNow, OperatorWrong } from '../../shared/interior-protocol';
import type { AnswersOf, InteriorOn } from './index';
import { partWords } from './problem-words';

/** Half a foot over a place the game looks for its room (core's gravityUpAt). */
const ROOM_RISE_FT = 0.5;
const OF = { operator: 'station', console: 'console', gunner: 'turret' } as const;
const WRONG: Readonly<Record<string, OperatorWrong>> = {
  'operator-seated-at-floor': 'low', 'operator-no-seat': 'noSeat', 'operator-off-floor': 'offFloor', 'operator-faces-away': 'away',
  'operator-screen-hidden': 'hidden', 'operator-below-screen': 'belowScreen', 'operator-below-window': 'belowWindow',
};

type V3 = api.Vec3;
const minus = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];

/** The room a place is in as the game finds it, and which way is up there. */
function roomAt(d: api.Design, at: V3): { readonly room: number | null; readonly up: V3 } {
  const room = api.voidContaining(d, [at[0], at[1], at[2] + ROOM_RISE_FT], api.FLIGHT_STATE, ['room']);
  const part = room === null ? null : api.getPart(d, room);
  const g = part ? (api.readSettings(part).gravity_up as unknown) : null;
  const long = Array.isArray(g) ? Math.hypot(...(g as number[])) : 0;
  return { room, up: long > 0 ? ((g as number[]).map((x) => x / long) as unknown as V3) : [0, 0, 1] };
}

/** A turret's gunner screen, as core reads it; null while it has none. */
function gunnerScreen(on: Pick<InteriorOn, 'design' | 'companion'>, part: number): OperatorNow['screen'] {
  const { screen } = api.turretInfo(on.design, on.companion, part);
  return screen && { at: screen.at, out: screen.facing };
}

/** The middle of a part's flat face and the way square to it. */
function screenOf(d: api.Design, part: number): OperatorNow['screen'] {
  const [face] = api.facesOf(d, part);
  const corners = face?.tris.flatMap((t) => t.map((v) => v.pos)) ?? [];
  if (corners.length < 3) return null;
  const mid = (k: 0 | 1 | 2): number => (Math.min(...corners.map((c) => c[k])) + Math.max(...corners.map((c) => c[k]))) / 2;
  const n = cross(minus(corners[1]!, corners[0]!), minus(corners[2]!, corners[0]!));
  const long = Math.hypot(...n);
  return long > 0 ? { at: [mid(0), mid(1), mid(2)], out: [n[0] / long, n[1] / long, n[2] / long] } : null;
}

export function operatorNow(on: Pick<InteriorOn, 'design' | 'companion'>, part: number): OperatorNow | null {
  const { design } = on;
  const spot = api.crewSpots(design, part).find((s) => s.kind === 'operator' || s.kind === 'console' || s.kind === 'gunner');
  if (!spot) return null;
  const of = OF[spot.kind as keyof typeof OF];
  const { room, up } = roomAt(design, spot.at);
  // The game looks a station up by the room that holds its operator, and passes over one in none
  // (OpenShoresMain@063e763 src/lib/data/designs/auscdesign.cpp:2055, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1514-1521).
  const wrong = of !== 'station' ? (room === null ? [{ what: 'noRoom' as const, by: null }] : []) : api.operatorNotes(design).filter((n) => n.parts.includes(part)).map((n) => {
    if (n.id !== 'operator-in-wall') return { what: WRONG[n.id]!, by: null };
    // One note for both; its title names the part when there is one.
    const by = /\bpart (\d+) goes through/.exec(n.title);
    return by ? { what: 'inWall' as const, by: partWords(on, Number(by[1]), null, undefined) } : { what: 'noRoom' as const, by: null };
  });
  return {
    part, of, at: spot.at, facing: spot.facing, inside: room, up, seated: /^Sit/.test(spot.posture ?? ''), facesScreen: spot.facesScreen,
    screen: of === 'station' ? screenOf(design, part) : of === 'turret' ? gunnerScreen(on, part) : null,
    overFloorFt: room === null ? null : api.heightAboveFloor(design, spot.at, api.FLIGHT_STATE, up),
    wrong,
  };
}

export const operatorAnswers: AnswersOf<'operator'> = { operator: (on, a) => operatorNow(on, a.part) };
