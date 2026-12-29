// SPDX-License-Identifier: MIT
// Shared entrance label helper (renderer/interior/column/way-words.ts) and problem strip ordering.
import { expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import type { InteriorProblem } from '../src/shared/interior-protocol';
import { TEXT } from '../src/shared/text';
import { wayWords } from '../src/renderer/interior/column/way-words';
import { stripItems } from '../src/renderer/interior/problem-strip';

it('a way in is called after the room it leads into, and one that is only marked says so', () => {
  const t = TEXT.interior;
  expect(wayWords({ names: ['Bridge', null], planned: false })).toBe(t.entrance.into('Bridge'));
  expect(wayWords({ names: [null], planned: true })).toBe(`${t.entrance.noRoom} · ${t.roomsList.marked}`);
});

it('the line under the view has the worst thing wrong with what is picked first, a room, a thing or a joint, else with the ship', () => {
  const problem = (id: string, severity: api.Problem['severity'], more: object = {}): InteriorProblem => ({ problem: { id, severity, parts: [], title: id, detail: '', fix: '' }, rooms: [], at: null, words: id, link: null, mend: [], ...more }) as unknown as InteriorProblem;
  const all = [problem('ship', 'error'), problem('room', 'warning', { rooms: ['Bridge'] }), problem('joint', 'warning', { link: 'link-1' }), { ...problem('thing', 'note'), problem: { id: 'thing', severity: 'note', parts: [7], title: '', detail: '', fix: '' } } as unknown as InteriorProblem];
  const first = (...a: Parameters<typeof stripItems>): string => a[0].length ? (stripItems(...a)[0] as { p: InteriorProblem }).p.problem.id : '';
  expect(first(all, [], [])).toBe('ship');
  expect(first(all, [], ['Bridge'])).toBe('room');
  expect(first(all, [], [], { parts: [7], link: null })).toBe('thing');
  expect(first(all, [], [], { parts: [], link: 'link-1' })).toBe('joint');
});
