// SPDX-License-Identifier: MIT
// The answers behind walked spaces: what is wrong with one as it is dragged, what a room costs the game, now and after a
// change that isn't made yet, and whose each part of a room is.
import * as api from '@drydock-soh/core/api';
import type { RoomCost } from '../../shared/interior-protocol';
import { trialEdits } from '../trial-edits';
import type { AnswersOf, InteriorOn } from './index';

function costOf(on: Pick<InteriorOn, 'design' | 'companion'>, of: api.LoadOf): RoomCost {
  const load = api.gameLoad(on.design, on.companion, of);
  const room = 'room' in of ? on.companion.rooms?.rooms[of.room] : undefined;
  const parts = room?.parts ?? [];
  return { load, ship: api.gameLoad(on.design, on.companion, null), patches: parts.filter((p) => p.job === 'walked' && p.part !== null).length, crew: room?.crew ?? false };
}

export const spaceAnswers: AnswersOf<'troubles' | 'load' | 'cost' | 'owned'> = {
  troubles: (on, a) => api.voidTroubles(on.design, on.companion, a.part, a.faces),
  load: (on, a) => api.gameLoad(on.design, on.companion, a.of),
  cost: (on, a) => (a.edits.length ? trialEdits(on as never, a.edits, (t) => costOf(t, a.of)) : costOf(on, a.of)),
  owned: (on, a) => a.owners.map((key) => api.ownedStates(on.design, on.companion, key)),
};
