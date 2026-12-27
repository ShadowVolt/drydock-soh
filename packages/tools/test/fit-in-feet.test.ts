// SPDX-License-Identifier: MIT
// fit_to_reference's places and sizes in the ship's coordinates. A box's own picture is the reference, so every size is
// known by hand; the words for each view and a part laid by place are held in the core's own tests (rust/src/fit).
import { afterAll, describe, expect, it } from 'vitest';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { render } from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import type { ToolResult } from '../src/tool';

const root = mkdtempSync(join(tmpdir(), 'drydock-fit-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));

const call = (s: Session, name: string, input: unknown = {}): Promise<ToolResult> => tools.find((t) => t.name === name)!.handler(s, input);

/** A session with a box hull, and its own picture from above as top.png. */
async function withBox(): Promise<{ s: Session; hull: number }> {
  const s = new Session(rootedFiles(root));
  await call(s, 'new_design', {});
  const r = await call(s, 'add_part_of_type', { type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[-10, -10, 0], [10, 10, 8]] }] } } });
  writeFileSync(join(root, 'top.png'), render(s.requireDoc('test').design, { view: 'top', textures: 'flat', labels: false, size: 600 }));
  return { s, hull: r.changed![0]! };
}
const fit = (s: Session, more: object = {}): Promise<ToolResult> =>
  call(s, 'compare_with_reference', { references: [{ view: 'top', path: 'top.png' }], length_ft: 20, beam_ft: 20, ...more });

describe('a fit in feet', () => {
  it('says that the inside of an outline is not compared', async () => {
    const { s } = await withBox();
    expect((await fit(s)).text).toContain('a floor and an opening score alike');
  });

  it('refuses a part that is not there', async () => {
    const { s, hull } = await withBox();
    await expect(fit(s, { part_ids: [hull + 50] })).rejects.toThrow(`no part ${hull + 50}`);
  });

  it('by_place without from_planes is refused', async () => {
    const { s } = await withBox();
    await expect(fit(s, { by_place: true })).rejects.toThrow('by_place goes with from_planes: true');
  });

  it('refuses a background pixel outside the picture', async () => {
    const { s } = await withBox();
    await expect(fit(s, { background: [5000, 5000] })).rejects.toThrow('outside');
  });

  it('takes a contrast from 1 to 441, 40 when left out', async () => {
    const { s } = await withBox();
    await fit(s); // the first fit of a session says more
    expect((await fit(s, { contrast: 40 })).text).toBe((await fit(s)).text);
    await expect(fit(s, { contrast: 500 })).rejects.toThrow('a number from 1 to 441');
  });

  it('a fit without the new fields scores as one that names every part', async () => {
    const { s, hull } = await withBox();
    const score = async (more: object): Promise<string> => /silhouette score ([\d.]+)/.exec((await fit(s, more)).text)![1]!;
    expect(await score({ part_ids: [hull] })).toBe(await score({}));
  });
});
