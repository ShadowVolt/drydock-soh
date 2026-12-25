// SPDX-License-Identifier: MIT
// swap_module's dry run for a design-level slot compares the system checks with the hold note, as the app's preview
// (systemChecks(x, { hold: true }), doc-server.ts) and the part path (the full check) do.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';

vi.mock('@drydock-soh/core/api', async (original) => {
  const real = await original<typeof import('@drydock-soh/core/api')>();
  return { ...real, systemChecks: vi.fn(real.systemChecks) };
});

const NOTE = 'No room void gives access to the hold.';

let base: string;
let root: string;
beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-swap-hold-'));
  root = join(base, 'project');
  mkdirSync(root);
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

describe("swap_module's dry run and the hold note", () => {
  it('compares both sides with the hold note, so a design with a hold and no Hold room has the note on both', async () => {
    // A hull with 30 m³ of hold and no room void set to Hold: the full check shows the hold note.
    const hull = api.applyEdit(api.newDesign('spacecraft', 'Hold'), api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-50, -50, -50], [50, 50, 50])) })).design;
    const d = api.applyEdit(hull, api.setVolumes([{ key: 'hold', m3: 30 }])).design;
    expect(api.checkDesign(d).problems.map((p) => p.title)).toContain(NOTE);
    writeFileSync(join(root, 'Ship.SoH'), api.saveDesign(d));
    const s = new Session(rootedFiles(root));
    await tools.find((t) => t.name === 'open_design')!.handler(s, { path: 'Ship.SoH' });
    const now = api.shipReport(s.requireDoc('t').design)!.powerPlant.module;
    const other = api.modulesFor('powerPlant').find((m) => m.cid !== now)!;

    const spy = vi.mocked(api.systemChecks);
    spy.mockClear();
    const r = await tools.find((t) => t.name === 'swap_module')!.handler(s, { slot: 'powerPlant', module: other.name, dry_run: true });
    expect(r.text.split('\n')[0]).toBe(`Dry run: swapping the powerPlant module to ${other.name} changes nothing yet. It would give:`);
    // Two calls, the design as it is and as the swap would leave it, each asked for the hold note and each giving it.
    expect(spy.mock.calls.length).toBe(2);
    for (const [, o] of spy.mock.calls) expect(o).toEqual({ hold: true });
    for (const res of spy.mock.results) expect((res.value as api.Problem[]).map((p) => p.title)).toContain(NOTE);
    // A module swap moves no hold volume, so the note neither starts nor clears.
    expect(r.text).not.toContain(`Starts: ${NOTE}`);
    expect(r.text).not.toContain(`Clears: ${NOTE}`);
    expect(s.requireDoc('t').undoLabel).toBeNull();
  });
});
