// SPDX-License-Identifier: MIT
// The hook's status and the poller (Systems S1 Task 7, after the 12-07 library plan's Task 3, with this plan's changes:
// no hookVersion; a reply with no `busy` field is an older hook; `waiting` is shown as the reason). Over the fake hook.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { HookClient } from '../src/main/library/hook-client';
import { QUIET_LIMIT_MS, STATUS_EVERY_MS, STATUS_WAIT_MS, StatusPoller, statusOf, statusText } from '../src/main/library/status';
import type { LibraryStatus } from '../src/shared/library';
import { TEXT } from '../src/shared/text';
import { FakeClock, FakeHook } from './helpers/fake-hook';

let dir: string;
let clock: FakeClock;
let hook: FakeHook;
let client: HookClient;
let poller: StatusPoller;
let told: LibraryStatus[];

const ready = (o: Record<string, unknown> = {}) => ({ ready: true, build: { label: '2.0.9.1', md5: 'e101e5507cedcdeba8b73f8fd502c2ca', known: true }, runMode: 2, inGame: true, inDesigner: false, busy: false, ...o });

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'hook-status-'));
  clock = new FakeClock();
  hook = new FakeHook(dir, { status: () => ready() });
  client = new HookClient({ dir, every: clock.every });
  told = [];
  poller = new StatusPoller({ client: () => client, why: () => TEXT.library.noFolder, every: clock.every, now: () => clock.now, changed: (s) => told.push(s) });
});
afterEach(() => {
  client.close();
  rmSync(dir, { recursive: true, force: true });
});

/** Moves the clock by `ms`, the hook answering every request it finds at each 250 ms. */
async function run(ms: number): Promise<void> {
  for (let t = 0; t < ms; t += 250) {
    hook.step();
    await clock.tick(250);
  }
}

describe('the status bar with an older hook', () => {
  const old = () => {
    const r = ready();
    delete (r as Record<string, unknown>).busy;
    return r;
  };

  it('while a job waits, the hook\'s silence reads as the request running, not as the game gone; with no job it is the game not answering', async () => {
    hook.script.status = old;
    poller.want('1:panel', true);
    await run(1000);
    expect(poller.oldHook).toBe(true);
    // A job waits: the old hook answers no status until it is done.
    poller.want('1:wait', true);
    hook.script.status = () => 'leave';
    await run(STATUS_EVERY_MS + STATUS_WAIT_MS + 1000);
    expect(statusText(poller.status)).toBe(TEXT.library.status.oldHookJob);
    expect(told.map(statusText)).not.toContain(TEXT.library.status.notRunning);
    // The job ended; the hook still answers nothing: now that means the game isn't there.
    poller.want('1:wait', false);
    await run(STATUS_EVERY_MS + STATUS_WAIT_MS + 1000);
    expect(statusText(poller.status)).toBe(TEXT.library.status.notRunning);
    poller.want('1:panel', false);
  });

  it('a wait that ends with nothing else asking leaves the last answered status, not "checking"', async () => {
    hook.script.status = old;
    poller.want('1:wait', true);
    await run(1000);
    expect(poller.oldHook).toBe(true);
    const answered = poller.status;
    expect(answered.kind).toBe('ready');
    hook.script.status = () => 'leave';
    await run(STATUS_EVERY_MS + STATUS_WAIT_MS + 1000);
    expect(poller.status).toEqual({ kind: 'notRunning', oldHook: true });
    poller.want('1:wait', false); // nobody asks now: no panel, no box
    expect(poller.status).toEqual(answered);
    expect(statusText(poller.status)).not.toBe(TEXT.library.status.checking);
  });
});

describe('the hook status', () => {
  it('reads the status replies the hook gives', () => {
    expect(statusOf(null).kind).toBe('notRunning');
    expect(statusOf({ id: 's', ok: true, ready: false, build: { label: '', md5: 'ABCDEF0123456789abcdef0123456789', known: false }, refusal: 'unknown build' })).toEqual({
      kind: 'refused', build: 'abcdef0123456789abcdef0123456789', text: TEXT.library.unknownBuild('abcdef0123456789abcdef0123456789'),
    });
    expect(statusOf({ id: 's', ok: false, error: 'Unknown op "status". Use …' }).kind).toBe('tooOld');
    expect(statusOf({ id: 's', ok: true, ...ready({ inDesigner: true }) })).toEqual({ kind: 'ready', build: '2.0.9.1', inGame: true, inStudio: true, busy: false, waiting: null, offline: false, oldHook: false });
    expect(statusOf({ id: 's', ok: true, ...ready({ runMode: 6 }) })).toMatchObject({ offline: true });
    // Fields of the wrong type count as missing; a build label is one plain line.
    expect(statusOf({ id: 's', ok: true, ready: true, build: { label: 'a\nb<i>' }, inGame: 'yes', busy: 1 })).toMatchObject({ build: 'a b<i>', inGame: false, busy: false, oldHook: true });
  });

  it('an unknown client build names the build and is said in words', () => {
    const s = statusOf({ id: 's', ok: true, ready: false, build: { label: '', md5: 'c1a90aaf6c7f40afb9d62d6159a0e116', known: false } });
    expect(statusText(s)).toBe(TEXT.library.status.refused('c1a90aaf6c7f40afb9d62d6159a0e116'));
    expect(statusText(statusOf({ id: 's', ok: true, ready: false, build: { label: '2.0.9', md5: 'c1a90aaf6c7f40afb9d62d6159a0e116' } }))).toContain('2.0.9');
  });

  it('the status bar says where the player is', () => {
    const t = TEXT.library.status;
    expect(statusText(statusOf({ id: 's', ok: true, ...ready({ inGame: false }) }))).toBe(t.ready('2.0.9.1'));
    expect(statusText(statusOf({ id: 's', ok: true, ...ready() }))).toBe(t.inGame);
    expect(statusText(statusOf({ id: 's', ok: true, ...ready({ inDesigner: true }) }))).toBe(t.inStudio);
    expect(statusText(statusOf({ id: 's', ok: true, ...ready({ runMode: 5 }) }))).toBe(t.offline);
    expect(statusText(statusOf({ id: 's', ok: true, ...ready({ busy: true, waiting: 'a library request is running' }) }))).toBe(t.busy);
    expect(statusText({ kind: 'notRunning' })).toBe(t.notRunning);
  });

  it('polls only while a panel or box is open, one at a time', async () => {
    hook.script.status = () => 'leave';
    poller.want('1:panel', true);
    expect(hook.waiting()).toHaveLength(1);
    await run(STATUS_WAIT_MS - 250);
    expect(hook.waiting()).toHaveLength(1);
    await run(500);
    // Not answered in time: notRunning, and the request withdrawn.
    expect(poller.status.kind).toBe('notRunning');
    expect(hook.waiting()).toHaveLength(0);
    // The next one comes STATUS_EVERY_MS after the first, never two at once.
    await run(STATUS_EVERY_MS - STATUS_WAIT_MS - 1000);
    expect(hook.waiting()).toHaveLength(0);
    await run(1000);
    expect(hook.waiting()).toHaveLength(1);
    poller.want('1:panel', false);
    hook.script.status = () => ready();
    await run(STATUS_EVERY_MS * 3);
    expect(hook.seen).toHaveLength(1); // the one out when polling stopped, answered; nothing more was sent
    expect(clock.running).toBe(0);
  });

  it('answers keep coming every 10 s while wanted, one request each', async () => {
    poller.want('1:panel', true);
    poller.want('2:panel', true);
    await run(STATUS_EVERY_MS * 3);
    expect(hook.seen.map((s) => s.op)).toEqual(['status', 'status', 'status']);
    expect(poller.status).toMatchObject({ kind: 'ready', inGame: true });
    expect(told).toHaveLength(1); // the same status isn't told again
    poller.checkNow();
    poller.checkNow();
    await run(250);
    expect(hook.seen).toHaveLength(4);
    expect(hook.results()).toEqual([]); // answered status results are removed
  });

  it('the game counts as quiet after 30 s with no status answer, and one answer resets it', async () => {
    hook.script.status = () => 'leave';
    poller.want('1:box', true);
    let fired = 0;
    poller.onQuiet('1:box', () => (fired += 1));
    await run(QUIET_LIMIT_MS - 250);
    expect(fired).toBe(0);
    await run(250);
    expect(fired).toBe(1);
    await run(QUIET_LIMIT_MS * 2);
    expect(fired).toBe(1);
    // A second spell: an answer at 20 s, then silence.
    const p2 = new StatusPoller({ client: () => client, why: () => '', every: clock.every, now: () => clock.now, changed: () => undefined });
    p2.want('2:box', true);
    let fired2 = 0;
    p2.onQuiet('2:box', () => (fired2 += 1));
    poller.want('1:box', false);
    await run(19_000);
    hook.script.status = () => ready();
    await run(STATUS_EVERY_MS); // the poll at 20 s is answered
    hook.script.status = () => 'leave';
    expect(fired2).toBe(0);
    // Answered at about 20.25 s; now at 29 s. Quiet from the answer, not from the start: 30 s after it, at 50.25 s.
    await run(20_000);
    expect(fired2).toBe(0);
    await run(2_000);
    expect(fired2).toBe(1);
    p2.want('2:box', false);
  });

  it('a dialog open in the game shows the hook\'s reason and the wait goes on', async () => {
    hook.script.status = () => ready({ busy: false, waiting: 'the game has a dialog open or is in the middle of a step' });
    poller.want('1:box', true);
    let fired = 0;
    poller.onQuiet('1:box', () => (fired += 1));
    await run(120_000);
    expect(fired).toBe(0);
    expect(poller.status).toMatchObject({ kind: 'ready', waiting: 'the game has a dialog open or is in the middle of a step' });
    expect(statusText(poller.status)).toBe(TEXT.library.status.waiting('the game has a dialog open or is in the middle of a step'));
  });

  it('busy replies keep the wait going and read as waiting for you', async () => {
    hook.script.status = () => ready({ busy: true, waiting: 'a library request is running', inDesigner: true });
    poller.want('1:box', true);
    let fired = 0;
    poller.onQuiet('1:box', () => (fired += 1));
    await run(120_000);
    expect(fired).toBe(0);
    expect(statusText(poller.status)).toBe(TEXT.library.status.busy);
    expect(hook.seen.length).toBe(12);
  });

  it('an older hook never ends a wait by itself, and says to update', async () => {
    hook.script.status = () => {
      const r = ready();
      delete (r as Record<string, unknown>).busy;
      return r;
    };
    poller.want('1:box', true);
    let fired = 0;
    poller.onQuiet('1:box', () => (fired += 1));
    await run(1000);
    expect(poller.oldHook).toBe(true);
    expect(statusText(poller.status)).toBe(TEXT.library.status.oldHook(TEXT.library.status.inGame));
    hook.script.status = () => 'leave';
    await run(120_000);
    expect(fired).toBe(0);
  });

  it('with no client, the status says why and nothing is sent', async () => {
    const p = new StatusPoller({ client: () => null, why: () => TEXT.library.linux, every: clock.every, now: () => clock.now, changed: () => undefined });
    p.want('1:panel', true);
    expect(p.status).toEqual({ kind: 'unavailable', text: TEXT.library.linux });
    await run(STATUS_EVERY_MS);
    expect(hook.waiting()).toEqual([]);
    p.want('1:panel', false);
  });
});
