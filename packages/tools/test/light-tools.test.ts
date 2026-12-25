// SPDX-License-Identifier: MIT
// Claude's room light tools: rooms by name, fixes listed before anything is made, and short answers. What a bake and a fix do
// to the ship is core's (core-rs: interior/proof/room_light.rs).
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';

let root: string;
beforeEach(() => void (root = mkdtempSync(join(tmpdir(), 'drydock-light-'))));
afterEach(() => rmSync(root, { recursive: true, force: true }));

const call = (s: Session, name: string, input: unknown = {}) => tools.find((t) => t.name === name)!.handler(s, input);

describe("Claude's room light tools", () => {
  it('lists the fixes of a Dim room without making one, and takes rooms by name', async () => {
    const s = new Session(rootedFiles(root));
    await call(s, 'new_design', { name: 'Light' });
    await call(s, 'add_room', { name: 'Lounge', walls: 'plain', light: 'Dim', at: [0, 0, 0], size: [12, 12, 9] });
    // A pane just past the far wall, with a side to each way: the window a fix is offered for.
    const pane = { shapes: [{ shape: 'box', args: [[-3, 6.1, 3], [3, 6.3, 7]] }] };
    await call(s, 'apply_edits', { edits: [{ op: 'addPartOfType', args: ['Window', { faces: pane }, null, { group: 'Lounge' }] }] });
    const { design, companion } = s.doc!;
    const { text } = await call(s, 'dim_room_fixes', { room: 'lounge' });
    expect(text).toMatch(/"window \d+": .*Would add/);
    expect(text.length).toBeLessThan(1500);
    expect(s.doc!.design).toBe(design);
    expect(s.doc!.companion).toBe(companion);
    const key = /"(window \d+)"/.exec(text)![1]!;
    expect((await call(s, 'dim_room_fixes', { room: 'Lounge', make: [key] })).text.length).toBeLessThan(1500);
    await call(s, 'undo');
    expect(s.doc!.design.parts).toHaveLength(design.parts.length);
    await expect(call(s, 'bake_room_light', {})).rejects.toThrow(/rooms or parts/);
  });
});
