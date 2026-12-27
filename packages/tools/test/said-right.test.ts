// SPDX-License-Identifier: MIT
// What Claude is told by a refusal, a warning or the line after a step: in the names tools and edits have now, with the form
// that works, and without rewording what the builder named. Checked by what is named and what is there, not by wording.
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { afterAll, describe, expect, it } from 'vitest';
import { rootedFiles } from '../src/files';
import { tools, viewTools } from '../src/index';
import { inNewNames, NAMES } from '../src/names';
import { Session } from '../src/session';

const root = mkdtempSync(join(tmpdir(), 'drydock-said-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));

const call = (s: Session, name: string, input: unknown = {}) => [...tools, ...viewTools].find((t) => t.name === name)!.handler(s, input);
const refusal = async (p: Promise<unknown>): Promise<string> => {
  try {
    await p;
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error('not refused');
};
const started = async (): Promise<Session> => {
  const s = new Session(rootedFiles(root));
  await call(s, 'new_design', { name: 'Said' });
  return s;
};
const box = (x: number, y: number, z: number) => ({ shape: { primitive: { kind: 'box', sizeFt: [x, y, z] } } });
const volumeLine = /Hull volume: [\d,]+ to [\d,]+ m³\./;

describe('old names on the way out', () => {
  it('says tools and edits as they are called now, and leaves paths and longer names alone', () => {
    expect(inNewNames('addBody needs its shape: addBody(shape, opts?)')).toBe('addShape needs its shape: addShape(shape, opts?)');
    expect(inNewNames('repair needs its repairId: repair(repairId, problem)')).toBe('fixProblem needs its repairId: fixProblem(repairId, problem)');
    expect(inNewNames('edit 2 (bridge): no')).toBe('edit 2 (bridgeOpenings): no');
    for (const kept of ['C:\\ships\\add_body.SoH', 'ships/add_body.SoH', 'add_part_of_type', 'the bridge (deck 2)', 'no repair is offered']) expect(inNewNames(kept)).toBe(kept);
    const list = inNewNames('there is no edit named "x"; the edits are addBody, addPart, repair');
    for (const [, , fn] of NAMES) if (fn) expect(list).not.toMatch(new RegExp(`\\b${fn}\\b`));
  });

  it("leaves a builder's own name as it is", () => {
    expect(inNewNames('part 3 (addBody) has no setCutter', ['addBody'])).toBe('part 3 (addBody) has no changeOrRemoveCut');
  });

  it('a refused tool names itself and its edit as they are called', async () => {
    const s = await started();
    const said = await refusal(call(s, 'add_shape', {}));
    expect(said).toContain('addShape(');
    expect(said).not.toContain('addBody');
    const twin = await refusal(call(s, 'copy_to_other_side', { part: 99 }));
    expect(twin.startsWith('copy_to_other_side:')).toBe(true);
  });
});

describe('ready-made shapes', () => {
  it('the description and the input show them, and a shape named the short way is told the form', async () => {
    const tool = tools.find((t) => t.name === 'add_shape')!;
    expect(tool.description).toContain('primitive');
    expect(JSON.stringify(tool.inputSchema)).toContain('sizeFt');
    const s = await started();
    const said = await refusal(call(s, 'add_shape', { shape: { kind: 'box', sizeFt: [10, 10, 10] } }));
    expect(said).toContain('primitive');
    expect(said).toContain('torus');
    await call(s, 'add_shape', box(10, 10, 10));
    expect(s.requireDoc('t').design.parts).toHaveLength(1);
  });
});

describe('after a step and after a refusal', () => {
  it('tells every large change of the hull volume, each time, as a figure alone', async () => {
    const s = await started();
    await call(s, 'add_shape', box(20, 40, 10));
    for (const y of [60, 120]) {
      const r = await call(s, 'add_shape', { shape: { primitive: { kind: 'box', sizeFt: [20, 40, 10] }, frame: [1, 0, 0, 0, 0, 1, 0, y, 0, 0, 1, 0, 0, 0, 0, 1] } });
      expect(r.text).toMatch(volumeLine);
      expect(r.text).not.toContain('by_part');
    }
  });

  it('a cut without options is told what goes in them', async () => {
    const s = await started();
    await call(s, 'add_shape', box(10, 10, 10));
    expect(await refusal(call(s, 'cut_part', { id: 1, cutter: { shapes: [] } }))).toContain("mode: 'subtract'");
  });

  it('a script that sets a name is refused with the tool that does', async () => {
    const s = await started();
    await call(s, 'add_shape', box(10, 10, 10));
    expect(await refusal(call(s, 'run_script', { description: 'name it', code: "api.setPartName(1, 'Aft post')" }))).toContain('name_part');
  });

  it("a script reads a loft's sections back", async () => {
    const s = await started();
    const profile = [[-5, -5], [5, -5], [5, 5], [-5, 5]];
    await call(s, 'add_section_loft', { spec: { axis: 'y', sections: [{ at: 0, profile }, { at: 20, profile }] } });
    const r = await call(s, 'run_script', { description: 'read it', code: 'return api.drawingOf(null, 1).drawing.sections.length + api.drawingOf(design, 1).drawing.sections.length;' });
    expect(r.text).toContain('4');
  });

  it('a loft by corners refuses rounded ends, naming the tool that rounds them', async () => {
    const s = await started();
    const shape = { axis: 'y', frame: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1], corners: [], half: false, sections: [], smooth: false, ends: 'both', round: { end: 2 } };
    expect(await refusal(call(s, 'add_loft_by_corners', { shape }))).toContain('add_section_loft');
    expect(api.EDIT_OPS).toContain('addForm');
  });
});

describe('the core\'s own words', () => {
  it('a pale drawing is told which contrast to try, and that one reads it', () => {
    const w = 60, h = 40;
    const pixels = new Uint8Array(w * h * 4);
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const v = x >= 10 && x < 50 && y >= 10 && y < 30 ? 232 : 252;
        pixels.set([v, v, v, 255], 4 * (y * w + x));
      }
    }
    const png = api.pixelsPng(w, h, pixels);
    const said = api.pictureOutline(png, { along: 'columns' }) as { unclear?: string };
    const named = Number(/contrast (\d+)/.exec(said.unclear ?? '')?.[1]);
    expect(named).toBeLessThan(40);
    expect(api.pictureOutline(png, { along: 'columns', contrast: named })).toHaveProperty('stations');
  });

  it('a rounded rectangle too round for its side is told in feet', () => {
    expect(() => api.roundedRectProfile(4, 4, 9)).toThrow(/9 ft.*4 ft/);
  });
});
