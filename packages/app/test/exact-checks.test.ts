// SPDX-License-Identifier: MIT
// The check worker's exact checks run apart: other checks are answered meanwhile, and a change ends the one that runs.
import { expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { ExactChecks, type ExactAnswer, type ExactAsk } from '../src/worker/exact-checks';

/** A CheckServer whose quick results say `exact`; a check's result names the design it was made of. */
function rig(exact: boolean) {
  let design = '';
  class Server {
    constructor(private readonly o: api.CheckServerOptions) {}
    get design() { return design; }
    handle(j: api.CheckJob): void {
      if (j.type === 'load') design = 'loaded';
      if ((j as { type: string }).type === 'patchBytes') design += '+';
      if (j.type === 'check') this.o.post({ type: 'checked', id: j.id, version: j.version, ok: true, ms: 0, result: { design, compressed: { exact } } as never });
    }
  }
  const said: string[] = [];
  const running: { ask: ExactAsk; done: (a: ExactAnswer) => void; ended: boolean }[] = [];
  const checks = new ExactChecks({
    api: { CheckServer: Server, saveDesign: (d: unknown) => d } as never,
    now: () => 0,
    post: (a) => said.push(a.type === 'checked' && a.ok ? `${a.id} ${(a.result as unknown as { design: string }).design} ${a.result.compressed!.exact ? 'exact' : 'quick'}` : JSON.stringify(a)),
    start: (ask, done) => {
      const r = { ask, done, ended: false };
      running.push(r);
      return { end: () => void (r.ended = true) };
    },
  });
  const check = (id: number, exactCompressed: boolean): void => checks.handle({ type: 'check', id, version: id, shapeNotes: false, exactCompressed });
  const finish = (n: number): void => running[n]!.done({ ok: true, result: { design: running[n]!.ask.bytes, compressed: { exact: true } } as never });
  checks.handle({ type: 'load', bytes: new Uint8Array() });
  return { checks, check, finish, running, said };
}

it('an exact check runs apart, one at a time, and the others are answered meanwhile', () => {
  const r = rig(false);
  r.check(1, true); r.check(2, true); r.check(3, false);
  expect(r.said).toEqual(['3 loaded quick']);
  expect(r.running).toHaveLength(1);
  r.finish(0); r.finish(1);
  expect(r.said).toEqual(['3 loaded quick', '1 loaded exact', '2 loaded exact']);
});

it('a change ends it: what waited is answered with the quick result of the design as it was, before the change is made', () => {
  const r = rig(false);
  r.check(1, true); r.check(2, true);
  r.checks.handle({ type: 'patchBytes', patch: new Uint8Array(1) });
  expect(r.running.map((x) => x.ended)).toEqual([true]);
  expect(r.said).toEqual(['1 loaded quick', '2 loaded quick']);
  r.check(3, true); r.finish(1);
  expect(r.said.at(-1)).toBe('3 loaded+ exact');
});

it('a design whose quick size is the exact one needs no second check', () => {
  const r = rig(true);
  r.check(1, true);
  expect([r.running.length, r.said]).toEqual([0, ['1 loaded exact']]);
});
