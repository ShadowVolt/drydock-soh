// SPDX-License-Identifier: MIT
// The tools for sheets, marks and panel lines: what their forms become before the core sees them; and what of sheets and marks needs the game's compressor, which cargo's cases haven't got.
import { mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { readFileSync } from 'node:fs';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { surfaceOf } from '@drydock-soh/core/api';
import * as api from '@drydock-soh/core/api';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { Session } from '../src/session';

const call = (s: Session, name: string, input: unknown = {}) => tools.find((t) => t.name === name)!.handler(s, input);
const entry = (s: Session) => surfaceOf(s.requireDoc('t').design as never, s.requireDoc('t').companion as never);
const strips = [
  { name: 'wall', heightFt: 4, color: { rgba: [120, 120, 120, 255] }, lines: [{ at: 0.5 }, { at: 0.6, kind: 'highlight' }] },
  { name: 'rail', heightFt: 0.5, color: { rgba: [60, 60, 60, 255] }, pattern: { kind: 'holes', spacingFt: 0.25, sizeFt: 0.1 } },
];

let root: string, s: Session;
beforeEach(async () => {
  root = mkdtempSync(join(tmpdir(), 'drydock-sheets-'));
  s = new Session(rootedFiles(root));
  s.projectRoot = root;
  await call(s, 'new_design', {});
  await call(s, 'save_design', { path: 'Ship.SoH' });
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

describe('set_trim_sheet', () => {
  it('fills in the defaults of lines and patterns, and changes a strip by its name alone', async () => {
    const made = await call(s, 'set_trim_sheet', { name: 'Trim', strips });
    const id = entry(s).textures.at(-1)!.id;
    expect(made.text).toContain(`${id} Trim`);
    const trim = () => Object.values(entry(s).stacks!)[0]!.layers.find((l) => l.strips)!.strips!;
    const [wall, rail] = trim().strips;
    expect(wall!.lines).toEqual([{ at: 0.5, widthFt: 0.03, kind: 'line', tone: -0.35 }, { at: 0.6, widthFt: 0.03, kind: 'highlight', tone: 0.25 }]);
    expect(rail!.pattern).toMatchObject({ at: 0.5, tone: -0.35 });
    await call(s, 'set_trim_sheet', { texture: id, strips: [{ name: 'rail' }, { name: 'wall', heightFt: 5 }] });
    expect(trim().strips).toEqual([rail, { ...wall, heightFt: 5 }]);
  });

  it('refuses a new strip with something missing, naming the strips that are there', async () => {
    await call(s, 'set_trim_sheet', { strips });
    const id = entry(s).textures.at(-1)!.id;
    await expect(call(s, 'set_trim_sheet', { texture: id, strips: [{ name: 'wal', heightFt: 5 }] })).rejects.toThrow(/needs its color; the strips that are there are "wall", "rail"/);
  });
});

describe('a font file', () => {
  it('is copied into the textures folder once, and list_sheets_and_marks names it as the tools take it', async () => {
    const font = join(fileURLToPath(new URL('.', import.meta.url)), '..', '..', 'core-rs', 'assets', 'fonts', 'Antonio.ttf');
    writeFileSync(join(root, 'Plate.ttf'), readFileSync(font));
    const colors = { background: [0, 0, 0], accents: [[200, 200, 200]], text: [255, 255, 255], ink: [0, 0, 0], dim: [90, 90, 90] };
    await call(s, 'set_screen_style', { name: 'ours', colors, font: 'Plate.ttf' });
    await call(s, 'set_screen_style', { name: 'theirs', colors, font: 'Plate.ttf' });
    // The file goes into the textures folder with the next save.
    await call(s, 'save_design', {});
    expect(readdirSync(join(root, 'textures')).filter((f) => f.endsWith('.ttf'))).toEqual(['Plate.ttf']);
    expect((await call(s, 'list_sheets_and_marks')).text).toContain('"font":"textures/Plate.ttf"');
    // A style that is there keeps what isn't given.
    await call(s, 'set_screen_style', { name: 'ours', bar: 2 });
    expect(entry(s).screenStyles!.ours).toMatchObject({ bar: 2, colors, font: { file: 'textures/Plate.ttf' } });
  });
});

it('a display is not drawn without a style: which one is for the user to say', async () => {
  await expect(call(s, 'add_screen', { layout: 'keypad', faces: [{ part: 1 }] })).rejects.toThrow(/style is needed/);
});

const trimOf = (s: Session, texture: string) => {
  const e = entry(s);
  const source = e.textures.find((t) => t.id === texture)!.source as { stack: string };
  return e.stacks![source.stack]!.layers.find((l) => l.strips)!.strips!;
};

it('a trim sheet on Auto keeps its density when only a color changes, and other heights ask Auto again', async () => {
  await call(s, 'set_trim_sheet', { name: 'Trim', strips });
  const id = entry(s).textures.at(-1)!.id;
  const was = trimOf(s, id).pxPerFt;
  // A part with a picture comes into the ship, so that Auto would go by that one's 640 px a foot.
  const png = api.generateTexture('grating', { sizePx: 64 }).png;
  await s.edit('Panel', [api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.1, 0.1, 0.1]) }, undefined, { group: 'Panel' } as never), api.addTexture({ png, file: 'textures/panel.png', name: 'Panel' } as never)]);
  const panel = entry(s).textures.at(-1)!.id;
  await s.edit('Once', [api.setTextureKind(panel, false)]);
  await s.edit('Show', [api.applyTexture([{ part: 1 }] as never, panel, { sources: { [panel]: png } } as never)]);
  await call(s, 'set_trim_sheet', { texture: id, strips: [{ name: 'wall', color: { rgba: [9, 9, 9, 255] } }, { name: 'rail' }], density: 'auto' });
  expect(trimOf(s, id).pxPerFt).toBe(was);
  await call(s, 'set_trim_sheet', { texture: id, strips: [{ name: 'wall', heightFt: 5 }, { name: 'rail' }], density: 'auto' });
  expect(trimOf(s, id).pxPerFt).not.toBe(was);
});

it("a mark's new text keeps the color and the edges its layer was given", async () => {
  await call(s, 'add_part_of_type', { type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[-10, -10, 0], [10, 10, 1]] }] } } });
  await s.edit('Mark', [api.addMark({ what: { text: 'NCC' }, at: [0, 0, 1], normal: [0, 0, 1], heightFt: 1 })]);
  const layer = () => Object.values(entry(s).stacks!)[0]!.layers.find((l) => l.text)!;
  const texture = entry(s).textures.at(-1)!.id;
  await s.edit('Color', [api.setLayer(texture, layer().id, { text: { color: { rgba: [200, 0, 0, 255] }, hard: false } } as never)]);
  const part = Number(Object.keys(s.requireDoc('t').companion.surface!.marks!)[0]);
  await s.edit('Text', [api.setMark(part, { text: 'USS' })]);
  expect(layer().text).toMatchObject({ text: 'USS', color: { rgba: [200, 0, 0, 255] }, hard: false });
});

it('a prop is found on its painted sheet after a display made that grow, and so is another copy', () => {
  const library = (...edits: api.Edit[]): api.DesignDocument => {
    const d = new api.DesignDocument(api.newDesign('spacecraft', 'Props') as never, { companion: { ...api.EMPTY_COMPANION, library: { id: `lib-${edits.length}`, next: 1, props: {} } } as never });
    for (const e of edits) d.apply(api.commandOf(e) as never);
    return d;
  };
  const list = (d: api.DesignDocument) => surfaceOf(d.design as never, d.companion as never).textures;
  const png = api.generateTexture('grating', { sizePx: 64 }).png;
  const from = library(
    api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) }),
    api.addTexture({ png, file: 'textures/panel.png', name: 'Panel' } as never),
  );
  const painted = list(from).at(-1)!.id;
  from.apply(api.commandOf(api.applyTexture([{ part: 1 }] as never, painted, { sources: { [painted]: png } } as never)) as never);
  from.apply(api.commandOf(api.startStack(painted, { sources: { [painted]: png } })) as never);
  from.apply(api.commandOfCompanionEdit(api.makeProp('Box', [1])) as never);
  const home = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
  const lib = { design: from.design, companion: from.companion, path: 'Props.SoH' } as never;
  const place = (x: number) => home.apply(api.commandOf(api.placeProps(lib, [{ prop: 'prop-1', matrix: api.translation([x, 0, 0]), roomGroup: null }])) as never);
  const same = () => api.propOverrides(home.design as never, home.companion as never).size === 0;
  const sheet = () => list(home).filter((t) => t.source && typeof t.source === 'object' && 'stack' in t.source);
  place(0);
  // Only a sheet with a slot to itself can grow. A picture gets one when it comes as one that repeats.
  home.apply(api.commandOf(api.setTextureKind(sheet()[0]!.id, false)) as never);
  expect([sheet().length, sheet()[0]!.place, same()]).toEqual([1, { slot: expect.any(Number) }, true]);
  for (const x of [5, 10]) {
    home.apply(api.commandOf(api.addScreen(sheet()[0]!.id, { layout: 'keypad', style: 'plain', sizePx: [64, 64] })) as never);
    const known = sheet()[0]!.pictures![0]! as { to?: number[]; sheet?: number[] };
    const size = surfaceOf(home.design as never, home.companion as never).stacks![(sheet()[0]!.source as { stack: string }).stack]!.size;
    expect([known.to, known.sheet, same()]).toEqual([[64, 64], size, true]);
    expect(api.readCompanion(api.writeCompanion(home.companion as never)).companion.surface!.textures.find((t) => t.id === sheet()[0]!.id)!.pictures).toEqual(sheet()[0]!.pictures);
    place(x);
    expect([sheet().length, same()]).toEqual([1, true]);
  }
});
