// SPDX-License-Identifier: MIT
// The page's own core fails in a call: the session says so in plain words once the design is shown again, the core's words go
// to the log, and the design is the one there was. The worker shares this thread's core, so it fails too: its requests are
// held, and its answer is the state it gave before.
import * as api from '@drydock-soh/core/api';
import { op } from '@drydock-soh/core-rs';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { DocumentSession } from '../src/renderer/document';
import { Selection } from '../src/renderer/view/picking';
import type { WholeEvent } from '../src/shared/doc-protocol';
import { TEXT } from '../src/shared/text';
import { FakeBridge } from './helpers/bridge';
import { loopDoc, settle } from './helpers/loop-host';
import { sampleBytes } from './helpers/sample';

/** Ends the module as a trap does: an argument that grows while it is written. */
const fail = (): void => {
  let n = 0;
  const grows = { get file() { return new Array((n += 40)).fill(0); } };
  expect(() => op('mirror.load', grows as never)).toThrow(/changed while it was written/);
};
const later = (): Promise<void> => new Promise((r) => setTimeout(r, 50));

let logged: unknown[][];
beforeEach(() => {
  logged = [];
  vi.spyOn(console, 'error').mockImplementation((...a) => void logged.push(a));
  vi.spyOn(console, 'warn').mockImplementation(() => undefined);
});
afterEach(() => vi.restoreAllMocks());

async function open() {
  const bridge = new FakeBridge();
  bridge.files.set('a.SoH', sampleBytes());
  const doc = loopDoc();
  const s = await DocumentSession.start(bridge, doc);
  const said: string[] = [];
  s.onMessage((t) => void said.push(t));
  await s.openPath('a.SoH');
  await settle();
  const whole = structuredClone(doc.server.sent.filter((e) => e.type === 'whole').at(-1)) as WholeEvent;
  said.length = 0;
  doc.holdPage();
  return { doc, s, said, bring: async () => (doc.inject({ ...whole, id: 1 }), settle()) };
}

it('says it once the design is back, in plain words, and every listener can read the design then', async () => {
  const { s, said, bring } = await open();
  const file = api.saveDesign(s.host.design), mark = s.host.mark, seen: string[] = [];
  s.host.onChange((_e, _by, _said, record) => void seen.push(`change ${record} ${s.host.design.parts.length}`));
  s.onViewBack(() => void seen.push(`back ${said.length}`));
  fail();
  await later();
  expect(said).toEqual([]);
  await bring();
  expect(seen).toEqual([`change null ${s.host.design.parts.length}`, 'back 0']);
  expect(said).toEqual([TEXT.document.viewRestarted]);
  expect(said[0]).not.toMatch(/core|memory/);
  expect(logged.flat().join(' ')).toContain('changed while it was written');
  expect(api.saveDesign(s.host.design)).toEqual(file);
  expect([s.host.mark, s.dirty]).toEqual([mark, false]);
});

it('after three failures in a minute it is left stopped, and says to save and open the design again', async () => {
  const { s, said, bring } = await open();
  for (let i = 0; i < 2; i++) {
    fail();
    await later();
    await bring();
  }
  expect(s.viewStopped).toBe(false);
  fail();
  await later();
  expect(s.viewStopped).toBe(true);
  expect(said).toEqual([TEXT.document.viewRestarted, TEXT.document.viewRestarted, TEXT.document.viewKeepsStopping]);
});

it('a listener of the selection that fails keeps no other from hearing, and tell() lets all hear again', () => {
  const sel = new Selection(), heard: string[] = [];
  let bad = true;
  sel.onChange(() => {
    if (bad) throw new Error('stopped');
    heard.push('panel');
  });
  sel.onChange(() => heard.push('status'));
  sel.set([4]);
  expect(heard).toEqual(['status']);
  bad = false;
  sel.tell();
  expect(heard).toEqual(['status', 'panel', 'status']);
});
