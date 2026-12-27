// SPDX-License-Identifier: MIT
// measure_picture: a drawing's places in pixels, in feet by two points, and in the ship's coordinates.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { rootedFiles } from '../src/files';
import { listedTool, tools } from '../src/index';
import { Session } from '../src/session';

/** A picture of 400 x 200 pixels: a dark box from (150, 60) to (250, 140) on light paper. */
const picture = (at?: (x: number, y: number) => number): Uint8Array => {
  const gray = new Uint8Array(400 * 200);
  for (let y = 0; y < 200; y++) for (let x = 0; x < 400; x++) gray[y * 400 + x] = at ? at(x, y) : x >= 150 && x < 250 && y >= 60 && y < 140 ? 40 : 235;
  return api.pixelsPng(400, 200, gray);
};
/** On the left side the bow is at the picture's left, 100 ft across, its middle 10 ft up. */
const plane: api.ReferencePlane = { id: 'ref-1', file: 'references/side.png', view: 'left', origin: [0, 5, 10], ...api.referenceFrame('left'), widthFt: 100, heightFt: 50, opacity: 0.5, locked: true, shown: true };

let base: string;
let s: Session;
beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-measure-'));
  const root = join(base, 'project');
  mkdirSync(join(root, 'references'), { recursive: true });
  writeFileSync(join(root, 'side.png'), picture());
  writeFileSync(join(root, 'mess.png'), picture((x, y) => 40 + ((x * 7919 + y * 104729 + x * y * 31) % 211)));
  writeFileSync(join(root, 'notes.txt'), 'notes');
  writeFileSync(join(root, 'references', 'side.png'), picture());
  writeFileSync(join(base, 'side.png'), picture());
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Sample') as never, { companion: { ...api.EMPTY_COMPANION, references: [plane, { ...plane, id: 'ref-2', view: null, u: [0.6, 0.8, 0], v: [0, 0, 1] }] } } as never);
  s = new Session(rootedFiles(root));
  s.attach(doc, join(root, 'Ship.SoH'), { companionUnreadable: false });
  s.projectRoot = root;
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const tool = () => tools.find((t) => t.name === 'measure_reference')!;
const run = (args: object) => tool().handler(s, args);
const text = async (args: object): Promise<string> => (await run(args)).text;
const FEET = /\d ft\b/;
/** The numbers after `name` in a text: "y -12.5 to 12.5". */
const after = (t: string, name: string): number[] => (new RegExp(`\\b${name} (-?[\\d.]+)(?: to (-?[\\d.]+))?`).exec(t) ?? []).slice(1).filter((x) => x !== undefined).map(Number);
const near = (a: readonly number[], b: readonly number[], by: number): void => {
  expect(a.length).toBe(b.length);
  a.forEach((v, i) => expect(Math.abs(v - b[i]!), `${a} and ${b}`).toBeLessThanOrEqual(by));
};

describe('measure_reference', () => {
  it('answers in pixels alone without a scale', async () => {
    const line = await text({ file: 'side.png', line: { row: 100 } });
    expect(line).toContain('400 x 200 pixels');
    expect(line).not.toMatch(FEET);
    const rows = line.split('\n').slice(2);
    expect(rows.length).toBe(2);
    near(after(rows[0]!, 'x'), [150], 0.1);
    near(after(rows[1]!, 'x'), [250], 0.1);
    expect(rows[0]).toContain('(235, 235, 235) to (40, 40, 40)');
    expect(rows[1]).toContain('100 px after the last');
    const out = await text({ file: 'side.png', outline: { along: 'rows', stations: 3 } });
    expect(out).not.toMatch(FEET);
    expect(out.split('\n').filter((l) => /^y \d/.test(l)).length).toBe(3);
    near(after(out.split('\n').find((l) => /^y \d/.test(l))!, 'x'), [150, 250], 0.1);
  });

  it('answers in feet by two points', async () => {
    const scale = { a: [100, 10], b: [300, 10], feet: 50 };
    const line = await text({ file: 'side.png', line: { row: 100 }, scale: { ...scale, zero: [200, 100] } });
    const rows = line.split('\n').slice(2);
    near(after(rows[0]!, 'right'), [-12.5], 0.05);
    near(after(rows[1]!, 'right'), [12.5], 0.05);
    expect(rows[1]).toContain('25 ft');
    // Up is plus, and the zero is 0 ft.
    const up = (await text({ file: 'side.png', line: { column: 200 }, scale: { ...scale, zero: [200, 140] } })).split('\n').slice(2);
    near(after(up[0]!, 'up'), [20], 0.05);
    near(after(up[1]!, 'up'), [0], 0.05);
    const out = await text({ file: 'side.png', outline: { along: 'rows', stations: 2 }, scale: { ...scale, zero: [200, 100] } });
    expect(out).toContain('25 ft wide');
    // Without a zero, feet count from the picture's bottom left corner, and the answer says so.
    const corner = await text({ file: 'side.png', line: { row: 100 }, scale });
    expect(corner).toContain('bottom left corner');
    near(after(corner.split('\n')[2]!, 'right'), [37.5], 0.05);
  });

  it("answers in the ship's coordinates for a picture in the scene", async () => {
    // Left side: the bow, +y, is at the picture's left; its middle is at y 5, z 10.
    const rows = (await text({ reference: 'ref-1', line: { row: 100 } })).split('\n').slice(2);
    near(after(rows[0]!, 'y'), [5 + 12.5], 0.1);
    near(after(rows[1]!, 'y'), [5 - 12.5], 0.1);
    const out = (await text({ reference: 'ref-1', outline: { along: 'columns', stations: 1 } })).split('\n');
    near(after(out.find((l) => /^x \d/.test(l))!, 'z'), [20, 0], 0.1);
    // A plane that isn't square to the ship gives whole points.
    const turned = (await text({ reference: 'ref-2', line: { row: 100 } })).split('\n')[2]!;
    expect(turned).toMatch(/\(-7\.5\d?, -5\.?\d*, 9\.8\d\) ft/);
  });

  it('refuses what it can\'t answer', async () => {
    const scale = { a: [100, 10], b: [300, 10], feet: 50 };
    await expect(run({ reference: 'ref-1', line: { row: 1 }, scale })).rejects.toThrow(/scale of its own/);
    await expect(run({ file: 'side.png', line: { row: 1 }, zoom: [0, 0, 5, 5] })).rejects.toThrow(/one of zoom, line and outline/);
    await expect(run({ file: 'side.png' })).rejects.toThrow(/one of zoom, line and outline/);
    await expect(run({ line: { row: 1 } })).rejects.toThrow(/file or reference/);
    await expect(run({ file: 'side.png', reference: 'ref-1', line: { row: 1 } })).rejects.toThrow(/file or reference/);
    await expect(run({ file: '../side.png', line: { row: 1 } })).rejects.toThrow(/^measure_reference: /);
    await expect(run({ file: 'gone.png', line: { row: 1 } })).rejects.toThrow(/^measure_reference: /);
    await expect(run({ file: 'notes.txt', line: { row: 1 } })).rejects.toThrow(/PNG or JPEG/);
    await expect(run({ reference: 'ref-9', line: { row: 1 } })).rejects.toThrow(/ref-1, ref-2/);
    await expect(run({ file: 'side.png', line: { row: 1 }, scale: { ...scale, b: [100, 10] } })).rejects.toThrow(/same place/);
    await expect(run({ file: 'side.png', line: { row: 1 }, scale: { ...scale, feet: 0 } })).rejects.toThrow(/feet/);
    await expect(run({ file: 'side.png', line: { row: 1 }, scale: { a: [1, 2] } })).rejects.toThrow(/scale/);
    await expect(run({ file: 'side.png', line: { row: 1, column: 1 } })).rejects.toThrow(/line is/);
    await expect(run({ file: 'side.png', line: { row: 200 } })).rejects.toThrow(/outside the picture/);
    await expect(run({ file: 'side.png', line: { from: [5, 5], to: [5, 5] } })).rejects.toThrow(/same place/);
    await expect(run({ file: 'side.png', zoom: [0, 0, 0, 5] })).rejects.toThrow(/no size/);
    await expect(run({ file: 'side.png', zoom: [0, 0, 5] })).rejects.toThrow(/zoom/);
    await expect(run({ file: 'side.png', outline: { along: 'up' } })).rejects.toThrow(/rows or columns/);
    await expect(run({ file: 'side.png', outline: { along: 'rows', step: 3 } })).rejects.toThrow(/step/);
  });

  it('says what background it went by and how much was unsure', async () => {
    const out = await text({ file: 'side.png', outline: { along: 'rows' } });
    expect(out).toContain('background (235, 235, 235)');
    expect(out).toContain('0% of the edge is unsure');
    const mess = await text({ file: 'mess.png', outline: { along: 'rows' } });
    expect(mess).toMatch(/can't be told/);
    expect(mess.slice(mess.indexOf("can't be told"))).not.toMatch(/\d/);
  });

  it('says at which stations a gap may be a pale part of the shape', async () => {
    const pale = (x: number, y: number): number => (x < 100 || x >= 300 || y < 50 || y >= 150 ? 255 : y < 100 && x >= 180 && x < 220 ? 246 : 90);
    writeFileSync(join(base, 'project', 'pale.png'), picture(pale));
    const out = (await text({ file: 'pale.png', outline: { along: 'rows', stations: 4 } })).split('\n');
    expect(out.find((l) => l.startsWith('At '))).toMatch(/^At 2 of 4 stations .*lower contrast/);
    expect(out.filter((l) => /^y \d.*faint traces in the gap x 180(\.\d)? to 2(19\.9|20)/.test(l)).length).toBe(2);
    const low = await text({ file: 'pale.png', outline: { along: 'rows', stations: 4 }, contrast: 10 });
    expect(low).not.toContain('faint');
    expect(tool().more).toMatch(/pale/);
  });

  it('zoom returns one picture', async () => {
    const r = await run({ file: 'side.png', zoom: [140, 50, 20, 20] });
    expect(r.images!.length).toBe(1);
    const png = r.images![0]!.png;
    expect(png.byteLength).toBe(png.buffer.byteLength);
    const size = api.pngSize(png);
    expect(Math.max(...size)).toBeLessThanOrEqual(1024);
    expect(Math.min(...size)).toBeGreaterThan(900);
  });

  it('its description is at most 500 characters', () => {
    expect(tool().description.length).toBeLessThanOrEqual(500);
    expect(tool().more).toMatch(/angle/);
    const listed = listedTool(tool());
    expect(JSON.stringify(listed.inputSchema).length).toBeLessThan(1500);
  });
});

describe('measure_reference on a soft picture', () => {
  it('says how soft the edges are, and nothing of sharp ones', async () => {
    const fade = (v: number, from: number, to: number) => Math.min(1, Math.max(0, (v + 0.5 - (from - 5)) / 10)) * Math.min(1, Math.max(0, (to + 5 - v - 0.5) / 10));
    writeFileSync(join(s.projectRoot!, 'soft.png'), picture((x, y) => Math.round(235 - 195 * fade(x, 150, 250) * fade(y, 60, 140))));
    const soft = await text({ file: 'soft.png', outline: { along: 'rows', stations: 3 } });
    expect(Number(/(\d+) px/.exec(soft.split('\n')[2]!)![1])).toBeGreaterThanOrEqual(5);
    const sharp = await text({ file: 'side.png', outline: { along: 'rows', stations: 3 } });
    expect(sharp.split('\n')[2]).toMatch(/^y \d/);
  });
});
