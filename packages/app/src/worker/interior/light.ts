// SPDX-License-Identifier: MIT
// The answers behind the room light panel: what a bake would go by, the bake worked out ahead a slice at a time so that the
// worker stays free between two, and what keeps a Dim room readable.
import * as api from '@drydock-soh/core/api';
import type { AnswersOf, InteriorOn } from './index';
import { withKept } from './kept';

const asked = ({ design, companion }: InteriorOn): Pick<InteriorOn, 'design' | 'companion'> => ({ design, companion });

/** Whether every area of the room is Dim, those of its fixes aside; and whether a bake is on it. */
function roomNow(on: InteriorOn, room: api.RoomRef): { readonly dim: boolean; readonly baked: boolean } {
  return withKept(on, room, (o, key) => {
    const areas = (o.companion.rooms?.rooms[key]?.light ?? []).filter((l) => !l.fix);
    const baked = o.companion.surface?.bakedLight?.parts ?? {};
    return { dim: areas.length > 0 && areas.every((l) => l.light === 'Dim'), baked: Object.keys(baked).length > 0 && api.roomContents(o.design, o.companion, key).some((c) => Object.hasOwn(baked, String(c.part))) };
  });
}

export const lightAnswers: AnswersOf<'roomLight' | 'bakeStep' | 'dimFixes'> = {
  roomLight: (whole, a) => {
    const on = asked(whole);
    const lights = api.lightFaces(on.design, on.companion, a.on);
    const rooms = a.on.filter((x): x is api.RoomRef => typeof x !== 'object');
    const now = rooms.map((r) => roomNow(whole, r));
    const baked = on.companion.surface?.bakedLight?.parts ?? {};
    return {
      lights: { parts: lights.length, faces: lights.reduce((n, l) => n + l.faces.length, 0) },
      notes: rooms.length ? api.dimRoomNotes(on.design, on.companion, rooms) : [],
      dim: rooms.length > 0 && now.every((r) => r.dim),
      baked: now.some((r) => r.baked) || a.on.some((x) => typeof x === 'object' && Object.hasOwn(baked, String(x.part))),
    };
  },
  bakeStep: (on, a) => {
    // The core keeps what is worked out, so a new list of steps goes on where the last one stopped.
    const step = api.bakeRoomLightSteps(on.design, on.companion, a.on, a.opts).next();
    return step.done ? { done: 1, of: 1 } : step.value;
  },
  dimFixes: (on, a) => withKept(on, a.room, (o, key) => api.dimFixes(o.design, o.companion, key)),
};
