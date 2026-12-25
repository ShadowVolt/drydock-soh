// SPDX-License-Identifier: MIT
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, expect, it } from 'vitest';
import type { TabId } from '../src/main/tabs';
import { UsageLog } from '../src/main/usage-log';

const TAB = 1 as TabId;

let dir: string;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'drydock-usage-'));
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

const logOf = (path: string): UsageLog =>
  new UsageLog({ dir, version: '1.0.0', pathOf: () => path, sessionBeside: () => 'S', paneRuns: () => true, changed: () => undefined, mayDelete: async () => true, showInFolder: () => undefined });

const file = (): string => readFileSync(join(dir, readdirSync(dir).find((f) => f.endsWith('.jsonl'))!), 'utf8');

it('writes op names and figures, and no path, value or name of what passes it', async () => {
  const log = logOf('/secret-folder/Secret Ship.SoH');
  await log.start(TAB, 'first');
  log.sent(TAB, { type: 'edit', edits: [{ op: 'movePart', name: 'Secret Part' }, { op: 'Secret Words', path: '/secret-folder' }] });
  log.sent(TAB, { type: 'view', view: { name: 'Secret View' } });
  log.called({ tab: TAB, tool: 'get_part', ok: true, ms: 3, bytes: 9, edited: false, brought: null, cleared: null });
  log.tokens({ session: 'S', model: 'claude-x', tokens: { input: 1, output: 2, cacheRead: null, cacheWrite: null } });
  log.close();
  expect(file()).not.toMatch(/secret/i);
  expect(file()).toContain('"ops":{"movePart":1,"unknown":1}');
  // The next day: the same build, with what it used.
  expect(logOf('/secret-folder/Secret Ship.SoH').status(TAB).tokens).toEqual({ input: 1, output: 2, cacheRead: null, cacheWrite: null });
});

it('writes nothing with no build, and nothing while the log is off', async () => {
  const log = logOf('/a.SoH');
  log.sent(TAB, { type: 'undo' });
  log.close();
  expect(readdirSync(dir)).toEqual([]);
  await log.start(TAB, '');
  await log.setLogging(TAB, false);
  const before = file();
  log.sent(TAB, { type: 'undo' });
  log.close();
  expect(file()).toBe(before);
});
