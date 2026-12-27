// SPDX-License-Identifier: MIT
// The app's tool host takes a tool's old name as its new one: the tab's worker is asked for the new one, and finds it.
import { FileRequests } from '@drydock-soh/mcp';
import { NAMES, tools } from '@drydock-soh/tools';
import { expect, it } from 'vitest';
import { appToolHost, type AppToolHostOptions } from '../src/main/mcp-backend';

it('sends either name to the tab as the listed one', async () => {
  const sent: string[] = [];
  const host = appToolHost({
    target: () => ({ win: 1, tab: 1 }),
    nameOf: () => 'Sample',
    tool: async (_id: unknown, name: string) => {
      sent.push(name);
      return { text: 'ran' };
    },
    requests: new FileRequests(),
  } as unknown as AppToolHostOptions);
  const listed = new Set(host.listed.map((t) => t.name));
  // add_reference_from_url and the file tools keep their names, so every renamed tool is the worker's.
  for (const [old, now] of NAMES) {
    expect(listed.has(now), now).toBe(true);
    expect(listed.has(old), old).toBe(false);
    sent.length = 0;
    await host.call(old, {});
    await host.call(now, {});
    expect(sent, old).toEqual([now, now]);
    expect(tools.some((t) => t.name === now), now).toBe(true);
  }
});
