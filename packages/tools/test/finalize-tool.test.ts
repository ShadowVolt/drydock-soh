// SPDX-License-Identifier: MIT
// finalize_design and suggest_hull_volume (tools/systems.ts, Systems S1 Task 6). The design is the archive's Scout (a
// ship the game finalizes), from SOH_FIXTURES; each case is skipped by name without it.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles, type FileAccess } from '../src/files';
import { replaceWhole } from '../src/layer-files';
import { tools } from '../src/index';
import { finalPathOf, NO_ACCEPT } from '../src/tools/systems';

const fixtures = process.env.SOH_FIXTURES ? resolve(process.env.SOH_FIXTURES) : resolve(__dirname, '../../../resources/Shores-of-Hazeron-v.7b2/Blueprints');
const SCOUT = join(fixtures, 'Spacecraft', 'Scout.SoH');
const have = existsSync(SCOUT);
const itScout = have ? it : it.skip;
const T = 120_000;

let base: string;
let root: string;
beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-finalize-'));
  root = join(base, 'project');
  mkdirSync(root);
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const call = (s: Session, name: string, input: unknown = {}) => tools.find((x) => x.name === name)!.handler(s, input);
async function refusal(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error('expected a refusal, got none');
}

/** Scout saved as Ship.SoH in the project and opened. */
async function opened(files: FileAccess = rootedFiles(root)): Promise<Session> {
  writeFileSync(join(root, 'Ship.SoH'), readFileSync(SCOUT));
  const s = new Session(files);
  await call(s, 'open_design', { path: 'Ship.SoH' });
  return s;
}

describe(`finalize_design${have ? '' : ' (skipped: Scout.SoH not found; set SOH_FIXTURES)'}`, () => {
  itScout('writes Name.final.SoH beside the design', async () => {
    const s = await opened();
    const before = readFileSync(join(root, 'Ship.SoH'));
    const r = await call(s, 'finalize_design');
    const out = join(root, 'Ship.final.SoH');
    expect(finalPathOf('Ship.SoH')).toBe('Ship.final.SoH');
    expect(r.text.startsWith(`Wrote ${out} (`)).toBe(true);
    expect(r.text).toMatch(/\([\d,]+ bytes\)\. The design itself is unchanged\./);
    const final = api.loadDesign(new Uint8Array(readFileSync(out)));
    expect(api.checkDesign(final).finalizeBlocked).toBe(false);
    // The design's file, its unsaved state, and no companion beside the final copy.
    expect(readFileSync(join(root, 'Ship.SoH'))).toEqual(before);
    expect(s.unsaved).toBe(false);
    expect(existsSync(join(root, 'Ship.final.drydock.json'))).toBe(false);
    // Its own file it writes again.
    expect((await call(s, 'finalize_design')).text).toMatch(/^Wrote/);
  }, T);

  itScout('unsaved changes are refused', async () => {
    const s = await opened();
    await call(s, 'set_design_properties', { patch: { name: 'Renamed' } });
    expect(await refusal(call(s, 'finalize_design'))).toMatch(/unsaved changes\. Save them with save_design first/);
    expect(existsSync(join(root, 'Ship.final.SoH'))).toBe(false);
  }, T);

  itScout("a file it didn't write is kept without replace", async () => {
    const s = await opened();
    const out = join(root, 'Ship.final.SoH');
    writeFileSync(out, 'not ours');
    expect(await refusal(call(s, 'finalize_design'))).toMatch(/this session didn't write it.*replace: true.*Nothing was written\./s);
    expect(readFileSync(out, 'utf8')).toBe('not ours');
    expect((await call(s, 'finalize_design', { replace: true })).text).toMatch(/^Wrote/);
    expect(readFileSync(out, 'utf8')).not.toBe('not ours');
  }, T);

  itScout('a write that fails leaves the old file whole', async () => {
    const files = rootedFiles(root);
    let fail = false;
    let reached = false;
    const flaky: FileAccess = { ...files, check: (p) => files.check(p), sameFile: (a, b) => files.sameFile(a, b), allow: (p) => files.allow(p), read: (p, o) => files.read(p, o), storeLayers: (d, l, o) => files.storeLayers(d, l, o), writeNew: (p, b) => files.writeNew(p, b),
      write: async (p, b, o) => {
        // The write that fails is the real one's last step: the temporary file is written and flushed, the rename throws.
        if (fail) {
          files.check(p);
          return replaceWhole(resolve(root, p), b, async () => {
            reached = readdirSync(root).some((n) => n.endsWith('.part'));
            throw new Error('disk full');
          });
        }
        return files.write(p, b, o);
      } };
    const s = await opened(flaky);
    await call(s, 'finalize_design');
    const out = join(root, 'Ship.final.SoH');
    const good = readFileSync(out);
    fail = true;
    expect(await refusal(call(s, 'finalize_design'))).toMatch(/couldn't be written \(disk full\)\. Any file there before is as it was\./);
    expect(readFileSync(out)).toEqual(good);
    // The temporary file existed when the rename failed, and none is left.
    expect(reached).toBe(true);
    expect(readdirSync(root).filter((n) => n.endsWith('.part'))).toEqual([]);
  }, T);

  itScout('suggest_hull_volume changes nothing', async () => {
    const s = await opened();
    const doc = s.requireDoc('t');
    const before = { bytes: api.saveDesign(doc.design), companion: api.writeCompanion(doc.companion), undo: doc.undoLabel };
    const r = await call(s, 'suggest_hull_volume');
    expect(r.text).toMatch(/^Hull volume now: [\d,]+ m³\./);
    expect({ bytes: api.saveDesign(doc.design), companion: api.writeCompanion(doc.companion), undo: doc.undoLabel }).toEqual(before);
    expect(s.unsaved).toBe(false);
  }, T);

  itScout('a call that still picks boxes is refused, writing nothing', async () => {
    const s = await opened();
    for (const accept of [[], ['core@0,0,0..1,1,1']]) await expect(call(s, 'finalize_design', { accept })).rejects.toThrow(NO_ACCEPT);
    expect(existsSync(join(root, 'Ship.final.SoH'))).toBe(false);
  }, T);
});

describe(`final copies only from finalize_design${have ? '' : ' (skipped: Scout.SoH not found; set SOH_FIXTURES)'}`, () => {
  itScout('save_design refuses a path ending in .final.SoH, in any case', async () => {
    const s = await opened();
    for (const path of ['Ship.final.SoH', 'Other.FINAL.soh']) {
      expect(await refusal(call(s, 'save_design', { path }))).toMatch(/ends in \.final\.SoH.*only finalize_design writes those.*Nothing was written\./s);
      expect(existsSync(join(root, path))).toBe(false);
    }
  }, T);

  itScout('a design opened from a final copy is saved over it by neither save_design nor finalize_design', async () => {
    writeFileSync(join(root, 'Ship.final.SoH'), readFileSync(SCOUT));
    const s = new Session(rootedFiles(root));
    await call(s, 'open_design', { path: 'Ship.final.SoH' });
    // Finalizing a final copy again is refused in words, and nothing named Ship.final.final.SoH is written.
    expect(await refusal(call(s, 'finalize_design'))).toMatch(/Ship\.final\.SoH is a final copy already.*Nothing was written\./s);
    expect(existsSync(join(root, 'Ship.final.final.SoH'))).toBe(false);
    // An edit, then a save over it, is refused: the file stays as it was.
    await call(s, 'set_design_properties', { patch: { name: 'Renamed' } });
    expect(await refusal(call(s, 'save_design'))).toMatch(/ends in \.final\.SoH/);
    expect(readFileSync(join(root, 'Ship.final.SoH'))).toEqual(readFileSync(SCOUT));
    // Under another name it saves, and that one finalizes.
    expect((await call(s, 'save_design', { path: 'Renamed.SoH' })).text).not.toMatch(/refused/i);
    expect((await call(s, 'finalize_design')).text).toContain(`Wrote ${join(root, 'Renamed.final.SoH')}`);
  }, T);
});
