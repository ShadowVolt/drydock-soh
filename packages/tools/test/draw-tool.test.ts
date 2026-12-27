// SPDX-License-Identifier: MIT
// draw_picture: what the tool adds to the core's drawPicture (rust/src/texture/draw/tests.rs has the drawing itself).
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { surfaceOf } from '@drydock-soh/core/api';
import { rootedFiles, Session, tools, type ToolResult } from '../src/index';

let base: string;
let s: Session;
const call = (name: string, input: unknown): Promise<ToolResult> => tools.find((t) => t.name === name)!.handler(s, input);
const textures = () => surfaceOf(s.doc!.design as never, s.doc!.companion as never);

beforeEach(async () => {
  base = mkdtempSync(join(tmpdir(), 'drydock-draw-'));
  s = new Session(rootedFiles(base));
  s.projectRoot = base;
  await call('new_design', {});
  await call('add_part_of_type', { type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[0, 0, 0], [8, 8, 8]] }] } } });
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const steps = [
  { kind: 'noise', size: [48, 6], name: 'streaks', ramp: [[0, [90, 60, 40]], [1, [120, 84, 58]]] },
  { kind: 'fill', color: [20, 20, 20], opacity: 0.5, mask: { step: 'streaks', invert: true } },
];

describe('draw_picture', () => {
  it('with no place it draws and shows, and changes nothing', async () => {
    const was = s.doc!.design;
    const r = await call('draw_picture', { width: 500, height: 3, px_per_ft: 100, steps });
    expect(s.doc!.design).toBe(was);
    expect(r.images).toHaveLength(2);
    expect(r.text).toContain('500 x 3 px in 2 steps');
  });

  it('puts a picture on faces at its true size, then on a layer of it, as one step each', async () => {
    const part = s.doc!.design.parts[0]!.id;
    await call('draw_picture', { width: 64, height: 32, px_per_ft: 32, steps, faces: [{ part }], projection: 'repeat', name: 'base' });
    const t = textures().textures.find((x) => x.name === 'base')!;
    expect(t.repeats).toBe(true);
    await call('start_texture_layers', { texture: t.id });
    await call('draw_picture', { texture: t.id, steps, name: 'over' });
    const now = textures().textures.find((x) => x.id === t.id)!;
    const layers = textures().stacks![(now.source as { stack: string }).stack]!.layers;
    expect(layers.at(-1)).toMatchObject({ name: 'over', kind: 'image' });
    await expect(call('draw_picture', { texture: t.id, width: 32, height: 32, steps })).rejects.toThrow(/64 x 32 px/);
  });

  it("refuses a color the design doesn't have, and what the core refuses, in its words", async () => {
    await expect(call('draw_picture', { width: 8, height: 8, steps: [{ kind: 'fill', color: 'rust' }] })).rejects.toThrow(/no named colors/);
    await expect(call('draw_picture', { width: 8, height: 8, steps: [{ kind: 'noise', size: 2 }] })).rejects.toThrow(/no color and no ramp/);
  });
});
