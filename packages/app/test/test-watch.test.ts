// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { guardPids, isAlive, watchedPids, watchLauncher } from '../src/main/test-watch';

describe('the test-run guard', () => {
  it('watches only the pids the environment names', () => {
    expect(watchedPids({})).toEqual([]);
    expect(watchedPids({ DRYDOCK_WATCH_PID: '' })).toEqual([]);
    expect(watchedPids({ DRYDOCK_WATCH_PID: 'abc' })).toEqual([]);
    expect(watchedPids({ DRYDOCK_WATCH_PID: '0' })).toEqual([]);
    expect(watchedPids({ DRYDOCK_WATCH_PID: '-5' })).toEqual([]);
    expect(watchedPids({ DRYDOCK_WATCH_PID: '1234,' })).toEqual([]);
    expect(watchedPids({ DRYDOCK_WATCH_PID: '1234' })).toEqual([1234]);
    expect(watchedPids({ DRYDOCK_WATCH_PID: '1234,99' })).toEqual([1234, 99]);
  });

  it('a process is alive unless signal 0 says there is none', () => {
    const err = (code: string) => () => { throw Object.assign(new Error(code), { code }); };
    expect(isAlive(1, () => true)).toBe(true);
    expect(isAlive(1, err('EPERM'))).toBe(true);
    expect(isAlive(1, err('ESRCH'))).toBe(false);
    expect(isAlive(process.pid)).toBe(true);
  });

  it('exits once, at the first tick after one of the launchers is gone, and stops ticking', () => {
    let tick: (() => void) | null = null;
    let stopped = 0;
    let alive = true; // pid 7 stays; 42 goes
    let exits = 0;
    watchLauncher([7, 42], { alive: (p) => p === 7 || alive, exit: () => exits++, every: (fn) => { tick = fn; return () => void stopped++; } });
    tick!(); tick!();
    expect(exits).toBe(0);
    alive = false;
    tick!();
    expect(exits).toBe(1); expect(stopped).toBe(1);
    tick!();
    expect(exits).toBe(1);
  });

  it("is armed only in an unpackaged app with the smoke test's settings folder set", () => {
    const smoke = { DRYDOCK_USER_DATA: 'x', DRYDOCK_WATCH_PID: '1234' };
    expect(guardPids(smoke, false)).toEqual([1234]);
    expect(guardPids(smoke, true)).toEqual([]); // the packaged app never watches
    expect(guardPids({ DRYDOCK_WATCH_PID: '1234' }, false)).toEqual([]); // the pid alone is not enough
    expect(guardPids({ DRYDOCK_USER_DATA: '', DRYDOCK_WATCH_PID: '1234' }, false)).toEqual([]);
    expect(guardPids({ DRYDOCK_USER_DATA: 'x' }, false)).toEqual([]);
  });
});
