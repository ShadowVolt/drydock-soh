// SPDX-License-Identifier: MIT
// start_drydock starts the recorded app, waits for its endpoint, and answers what it finds.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { fakeApp, isError, record, setupLauncherTests, setupStandIn, standInExe, standInRig, start, stopStandIn, textOf } from './launcher-helpers';

setupLauncherTests();
setupStandIn();

describe("the launcher's start_drydock", () => {
  it('starts the recorded app detached, with no arguments and without ELECTRON_RUN_AS_NODE, waits for its endpoint and names the design', async () => {
    const r = await standInRig('on');
    try {
      record(r.dir, standInExe);
      const answer = await start(r, { path: 'C:\\Windows\\System32\\calc.exe', args: ['--evil'] });
      expect(isError(answer)).toBe(false);
      expect(textOf(answer)).toBe(`Design: Stand-in.SoH\n${TEXT.claude.start.started}`);
      const seen = JSON.parse(readFileSync(join(r.dir, 'standin.args'), 'utf8')) as { argv: string[]; cwd: string; runAsNode: string | null };
      expect(seen.argv).toHaveLength(1);
      expect(seen.runAsNode).toBe(null);
      // The next call goes to it over the same connection.
      expect(textOf(await r.call('get_selection'))).toBe('Design: Stand-in.SoH\nran get_selection');
      // Called again it is open already: nothing more starts.
      const pid = readFileSync(join(r.dir, 'standin.pid'), 'utf8');
      expect(textOf(await start(r))).toBe(`Design: Stand-in.SoH\n${TEXT.claude.start.alreadyOpen}`);
      expect(readFileSync(join(r.dir, 'standin.pid'), 'utf8')).toBe(pid);
      // It outlives the launcher.
      await r.client.close();
      await new Promise((res) => setTimeout(res, 300));
      expect(() => process.kill(Number(pid), 0)).not.toThrow();
    } finally {
      stopStandIn(r.dir);
    }
  });

  it("just after a start, while the window has no design yet, it asks again and still names the design", async () => {
    const r = await standInRig('late');
    try {
      record(r.dir, standInExe);
      expect(textOf(await start(r))).toBe(`Design: Stand-in.SoH\n${TEXT.claude.start.started}`);
    } finally {
      stopStandIn(r.dir);
    }
  });

  it('called again and again once Drydock is reachable, it says so each time and starts nothing more, so the window is not brought forward', async () => {
    const r = await standInRig('on');
    try {
      record(r.dir, standInExe);
      expect(textOf(await start(r))).toBe(`Design: Stand-in.SoH\n${TEXT.claude.start.started}`);
      // One after another, and several at once.
      for (let i = 0; i < 3; i++) expect(textOf(await start(r))).toBe(`Design: Stand-in.SoH\n${TEXT.claude.start.alreadyOpen}`);
      for (const a of await Promise.all([start(r), start(r), start(r)])) expect(textOf(a)).toBe(`Design: Stand-in.SoH\n${TEXT.claude.start.alreadyOpen}`);
      await new Promise((res) => setTimeout(res, 500));
      expect(readFileSync(join(r.dir, 'standin.runs'), 'utf8')).toBe('x');
    } finally {
      stopStandIn(r.dir);
    }
  });

  it('while it waits after a start, an endpoint left on a pipe another process answers without proof is not taken for Drydock', async () => {
    const r = await standInRig('off', 1500);
    const squatter = await fakeApp(r.dir, () => undefined, `${JSON.stringify({ drydock: 1, ok: true })}\n`);
    try {
      record(r.dir, standInExe);
      const answer = await start(r);
      expect(textOf(answer)).toBe(TEXT.claude.start.connectOff);
      expect(existsSync(join(r.dir, 'standin.pid'))).toBe(true);
      expect(squatter.seen).toEqual([]);
    } finally {
      stopStandIn(r.dir);
      await squatter.close();
    }
  });

  it('when the endpoint never appears (the connection is off) it says Drydock is open and how to turn it on', async () => {
    const r = await standInRig('off', 1500);
    try {
      record(r.dir, standInExe);
      const answer = await start(r);
      expect(isError(answer)).toBe(true);
      expect(textOf(answer)).toBe(TEXT.claude.start.connectOff);
      expect(existsSync(join(r.dir, 'standin.pid'))).toBe(true);
    } finally {
      stopStandIn(r.dir);
    }
  });
});
