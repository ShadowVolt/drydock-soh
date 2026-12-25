// SPDX-License-Identifier: MIT
// A pick's stored faces as arrays (questions.uvView), for what works on places and slots: a fade over the picked faces,
// a projection's start, the images they show. Each part in the state the pick names, or the one stored when it names
// none, as the edits read a pick; the UV editor's own view (uv-pick.ts uvViewOf) takes the states shown instead.
import * as api from '@drydock-soh/core/api';
import type { UvUnit } from '@drydock-soh/core-rs';
import { questions } from '../../shared/questions';
import { noAnswer } from '../core-log';

/** The meshes of pick `faces`, each with the faces picked that have a triangle; a part or state that isn't there is left out. */
export function pickedMeshes(d: api.Design, faces: readonly api.UvSelection[]): readonly UvUnit[] {
  const named = faces.flatMap((s): api.UvSelection[] => {
    if (typeof s.state === 'number') return [s];
    try {
      const st = api.storedStates(d, s.part);
      return [st ? { ...s, state: st.current } : s];
    } catch (err) {
      noAnswer("a picked part's states", err);
      return [];
    }
  });
  return questions.uvView({ design: d, companion: api.EMPTY_COMPANION }, named, 'base');
}

/** The box of the picked faces' corners; null for none. */
export function pickedBox(units: readonly UvUnit[]): { min: api.Vec3; max: api.Vec3 } | null {
  const min: [number, number, number] = [Infinity, Infinity, Infinity], max: [number, number, number] = [-Infinity, -Infinity, -Infinity];
  let any = false;
  for (const u of units) for (let i = 0; i < u.pos.length; i++) {
    const k = i % 3, x = u.pos[i]!;
    any = true;
    min[k] = Math.min(min[k]!, x);
    max[k] = Math.max(max[k]!, x);
  }
  return any ? { min, max } : null;
}

/** The palette slots the picked faces store (a texture index's low four bits: 15 is drawn as 14). */
export function pickedSlots(units: readonly UvUnit[]): Set<number> {
  const out = new Set<number>();
  for (const u of units) for (const s of u.slots) out.add(s);
  return out;
}
