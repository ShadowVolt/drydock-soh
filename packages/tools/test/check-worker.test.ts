// SPDX-License-Identifier: MIT
// The check worker on a real Node thread: a CheckHost in a worker_thread, a CheckClient on this side. These tests run a
// thread, so each starts its own and stops it; they assert outcomes (what came back, what was refused), never counts or
// times, since a worker's start-up time depends on the machine.
import { once } from 'node:events';
import { tmpdir } from 'node:os';
import { Worker } from 'node:worker_threads';
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { nodePort, startCheckWorker } from '../src/worker/check-worker';

const room = (): api.Edit => api.addRoom({ box: [[0, 0, 0], [20, 20, 10]] }, { name: 'Bridge' });
const base = (): api.Design => api.newDesign('spacecraft', 'S');

describe('the check worker', () => {
  it('opens a design in the worker, edits it, and the checks land for the last version', async () => {
    const { client, stop } = startCheckWorker();
    try {
      await client.open(api.saveDesign(base()));
      const e = await client.edit('add room', [room()]);
      const c = await client.checksFor(e.version);
      const expected = api.allChecks(api.applyEdit(base(), room()).design);
      expect(c.result.problems).toEqual(expected.problems);
      expect(client.updating).toBe(false);
    } finally {
      await stop();
    }
  });

  it('runs on the core of the tools, whatever folder the process was started in', async () => {
    // tsx would look for a tsconfig from the working folder up, and find none here to say which core the tools run on.
    const before = process.cwd();
    process.chdir(tmpdir());
    const { client, stop } = startCheckWorker();
    try {
      await client.open(api.saveDesign(base()));
      const e = await client.edit('add room', [room()]);
      const c = await client.checksFor(e.version);
      expect(c.result.problems).toEqual(api.allChecks(api.applyEdit(base(), room()).design).problems);
    } finally {
      process.chdir(before);
      await stop();
    }
  });

  it('a refused edit rejects with the core\'s message', async () => {
    const { client, stop } = startCheckWorker();
    try {
      await client.open(api.saveDesign(base()));
      const direct = (() => {
        try {
          api.applyEdit(base(), api.transformParts([999999], api.translation([1, 0, 0])));
          return null;
        } catch (e) {
          return (e as Error).message;
        }
      })();
      expect(direct).not.toBeNull();
      await expect(client.edit('bad', [api.transformParts([999999], api.translation([1, 0, 0]))])).rejects.toThrow(direct!);
    } finally {
      await stop();
    }
  });

  it('stop ends the thread, and a call made after it is refused', async () => {
    const { client, stop, worker } = startCheckWorker();
    await client.open(api.saveDesign(base()));
    const exited = once(worker, 'exit');
    await stop();
    await exited;
    await expect(client.save()).rejects.toThrow(/stopped/);
  });

  it('stopping the worker rejects a call that is waiting, and clears updating', async () => {
    const { client, stop } = startCheckWorker();
    await client.open(api.saveDesign(base()));
    const e = await client.edit('add room', [room()]);
    const waiting = client.checksFor(e.version + 100);
    const outcome = waiting.then(() => 'resolved', (err: Error) => err.message);
    await stop();
    expect(await outcome).toMatch(/stopped/);
    expect(client.updating).toBe(false);
  });
});

describe('nodePort', () => {
  it('a worker that crashes rejects the call waiting on it, with its message', async () => {
    const worker = new Worker(
      "const { parentPort } = require('node:worker_threads'); parentPort.on('message', () => { throw new Error('check worker test crash'); });",
      { eval: true },
    );
    const client = new api.CheckClient(nodePort(worker));
    await expect(client.open(api.saveDesign(base()))).rejects.toThrow(/check worker test crash/);
    expect(client.updating).toBe(false);
    await worker.terminate();
  });
});
