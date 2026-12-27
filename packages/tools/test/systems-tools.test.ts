// SPDX-License-Identifier: MIT
// The Systems tools (tools/systems.ts): systems_report, set_quality, set_volumes, list_modules, swap_module; fit_volumes
// and set_design_properties' note from the edit tools; and what save_design settles and refuses.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { FileRefused, rootedFiles } from '../src/files';
import { tools } from '../src/index';
import type { ToolDef } from '../src/tool';

let base: string;
let root: string;
beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-systems-'));
  root = join(base, 'project');
  mkdirSync(root);
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const tool = (name: string): ToolDef => {
  const t = tools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t;
};
const call = (s: Session, name: string, input: unknown = {}) => tool(name).handler(s, input);
async function refusal(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error('expected a refusal, got none');
}

/** A spacecraft with a box hull 100 ft on a side, a helm and a power plant volume, saved as Ship.SoH and opened. */
async function opened(): Promise<{ s: Session; V: number }> {
  const d = api.applyEdits(api.newDesign('spacecraft', 'Tender'), [
    api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-50, -50, -50], [50, 50, 50])) }),
    api.addPartOfType('StationHelm', { at: [0, 10, -45], facing: [0, -1, 0] }),
  ]).design;
  writeFileSync(join(root, 'Ship.SoH'), api.saveDesign(d));
  const s = new Session(rootedFiles(root));
  await call(s, 'open_design', { path: 'Ship.SoH' });
  return { s, V: api.hullVolume(d)! };
}
const m3Of = (s: Session, key: string): number => api.allocations(s.requireDoc('t').design).find((a) => a.key === key)!.m3;
const g = (x: number): string => x.toLocaleString('en-US');

describe('the Systems tools', () => {
  it('systems_report gives the report at the chosen quality, sections picked', async () => {
    const { s } = await opened();
    const r = await call(s, 'systems_report');
    expect(r.text.split('\n')[0]).toMatch(/^Report at Q125 \(the chosen quality\); Min Quality, which Finalize checks, is \d+\.$/);
    expect(r.text).toContain('Hull:');
    const hull = await call(s, 'systems_report', { sections: ['hull'] });
    expect(hull.text).not.toContain('Engineering:');
    expect(await refusal(call(s, 'systems_report', { sections: ['bridge'] }))).toMatch(/there is no section "bridge"/);
    expect(await refusal(call(s, 'systems_report', { quality: 0 }))).toMatch(/1 to 255/);
  });

  it('systems_report at 252 leaves the chosen quality alone', async () => {
    const { s } = await opened();
    const doc = s.requireDoc('t');
    const before = api.writeCompanion(doc.companion);
    const r = await call(s, 'systems_report', { quality: 252 });
    expect(r.text.split('\n')[0]).toMatch(/^Report at Q252 \(the chosen quality stays Q125\)/);
    expect(api.writeCompanion(doc.companion)).toBe(before);
    expect(api.qualityOf(doc.companion)).toBe(125);
    expect(doc.undoLabel).toBeNull();
    expect(s.unsaved).toBe(false);
    // The numbers differ with the quality (the report's module lines name it).
    expect(r.text).not.toEqual((await call(s, 'systems_report')).text);
  });

  it('set_parts_quality sets the chosen quality as one undo step, and the report follows it', async () => {
    const { s } = await opened();
    const r = await call(s, 'set_parts_quality', { quality: 252 });
    expect(r.text).toBe('Set quality 252: the chosen quality changed.');
    expect(api.qualityOf(s.requireDoc('t').companion)).toBe(252);
    expect((await call(s, 'systems_report')).text.split('\n')[0]).toMatch(/^Report at Q252 \(the chosen quality\)/);
    await call(s, 'undo');
    expect(api.qualityOf(s.requireDoc('t').companion)).toBe(125);
    expect(await refusal(call(s, 'set_parts_quality', { quality: 300 }))).toMatch(/1 to 255/);
  });

  it("set_parts_quality's answer says what Min Quality refuses and the chosen quality passes", async () => {
    // A warp ship whose capacitor engages its drive at Q252 and not at its Min Quality 1 (core checks-combat.test.ts).
    const station = (type: string, x: number, module: number): api.Edit => api.addPartOfType(type, { at: [x, 0, 3], facing: [0, -1, 0] }, { module });
    let d = api.applyEdits(api.newDesign('spacecraft', 'Warp'), [
      api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-30, -60, -15], [30, 60, 15])) }),
      api.addPartOfType('RoomVoid', { faces: api.box([-20, -10, 0], [20, 10, 8]) }),
      // Command and control, sensor, kinetic shield, energy weapon bay and Warp 2 FTL drive modules.
      station('StationHelm', -15, 234), station('StationSensor', -9, 263), station('StationShield', -3, 241), station('StationFireControl', 3, 252), station('StationEngineer', 9, 591),
    ]).design;
    const [bay, ftl] = [d.parts[5]!.id, d.parts[6]!.id];
    d = api.applyEdit(d, api.setDesignProperties({ props: {
      minQuality: 1, armor: 600, skeleton: 900, capacitor: 300, cryoBerths: 10, fuel: 200, hold: 100, lifeSupport: 20, maneuverDrive: 900, powerPlant: 400,
      sensors: 100, shields: 150, bays: [{ partId: bay, m3: 300 }], ftl: [{ partId: ftl, m3: 400 }],
    } })).design;
    writeFileSync(join(root, 'Warp.SoH'), api.saveDesign(d));
    const s = new Session(rootedFiles(root));
    await call(s, 'open_design', { path: 'Warp.SoH' });
    const gap = api.qualityGap(d, 252);
    expect(gap.map((p) => p.id)).toEqual(['ftl-capacitor-inadequate']);
    const r = await call(s, 'set_parts_quality', { quality: 252 });
    expect(r.text).toMatch(/\nIf the ship will be built from parts of Q252 or better, raise Min Quality/);
    expect(r.text.split('\n').slice(0, 2).join('\n')).toBe(`Set quality 252: the chosen quality changed.\nFinalize checks at the design's Min Quality 1, and there it refuses: ${gap[0]!.title.replace(/\.$/, '')}. At Q252 these pass.`);
    expect((await call(s, 'systems_report')).text.split('\n')[1]).toBe(r.text.split('\n')[1]);
    // At a quality that passes nothing more, there is no such line.
    expect((await call(s, 'set_parts_quality', { quality: 1 })).text).toBe('Set quality 1: the chosen quality changed.');
  });

  it('set_volumes applies in order and says what moved, framework included', async () => {
    const { s, V } = await opened();
    const r = await call(s, 'set_volumes', { volumes: { armor: 1000, fuel: 2000 } });
    expect([m3Of(s, 'armor'), m3Of(s, 'fuel'), m3Of(s, 'framework')]).toEqual([1000, 2000, V - 3000]);
    expect(r.text).toContain(`Moved: Armor: 0 to 1,000 m³; Fuel: 0 to 2,000 m³; Framework: 0 to ${g(V - 3000)} m³, by the game's rule.`);
    expect(r.text).toContain(`Allocated ${g(V)} m³ of ${g(V)} m³.`);
    expect(r.warnings ?? []).toEqual([]);
    expect(s.requireDoc('t').undoLabel).toBe('set volumes');
    // rebalance false refuses a total over the hull, and changes nothing.
    const bytes = s.requireDoc('t').save();
    expect(await refusal(call(s, 'set_volumes', { volumes: { hold: 10 }, rebalance: false }))).toMatch(/10 m³ more than the hull's .* Nothing was changed\./);
    expect(s.requireDoc('t').save()).toEqual(bytes);
    expect(await refusal(call(s, 'set_volumes', { volumes: { cargo: 10 } }))).toMatch(/there is no volume "cargo"/);
    expect(await refusal(call(s, 'set_volumes', { volumes: { bays: { 7: 10 } } }))).toMatch(/key "bay:7" isn't one of this design's/);
  });

  it('set_volumes reads only the edit\'s own note as "Moved:" and passes any other warning on', async () => {
    const { s } = await opened();
    // A link or live-symmetry note joins the edit's notes in a real session; here one is added to what the edit answers.
    const real = s.edit.bind(s);
    s.edit = async (...args: Parameters<typeof s.edit>) => {
      const r = await real(...args);
      return { ...r, warnings: [...(r.warnings ?? []), 'A linked copy was not moved.'] };
    };
    const r = await call(s, 'set_volumes', { volumes: { armor: 1000 } });
    expect(r.text).toContain('Moved: Armor: 0 to 1,000 m³; Framework:');
    expect(r.text).not.toContain('Moved: A linked copy');
    expect(r.warnings).toEqual(['A linked copy was not moved.']);
  });

  it('dry_run changes nothing', async () => {
    const { s } = await opened();
    const doc = s.requireDoc('t');
    const before = { bytes: doc.save(), companion: api.writeCompanion(doc.companion) };
    const now = api.shipReport(doc.design)!.powerPlant.module;
    const other = api.modulesFor('powerPlant').find((m) => m.cid !== now)!;
    const r = await call(s, 'swap_module', { slot: 'powerPlant', module: other.name, dry_run: true });
    expect(r.text.split('\n')[0]).toBe(`Dry run: swapping the powerPlant module to ${other.name} changes nothing yet. It would give:`);
    expect(r.text).toContain('Report lines at Q125:');
    // It says what it compares: the system checks, not the design notes the swap itself reports.
    expect(r.text.split('\n').at(-1)).toBe('The dry run compares the system checks only; the swap itself reports design notes too.');
    expect({ bytes: doc.save(), companion: api.writeCompanion(doc.companion) }).toEqual(before);
    expect(doc.undoLabel).toBeNull();
  });

  it('dry_run of the module already fitted says that nothing would change', async () => {
    const { s } = await opened();
    const now = api.shipReport(s.requireDoc('t').design)!.powerPlant.module;
    const r = await call(s, 'swap_module', { slot: 'powerPlant', module: String(now), dry_run: true });
    expect(r.text).toBe(`${api.moduleInfo(now)!.name} is fitted already; nothing would change.`);
  });

  it('swap_module swaps, gives the report lines that differ and the problems that start or clear, and refuses another system', async () => {
    const { s } = await opened();
    const doc = s.requireDoc('t');
    const now = api.shipReport(doc.design)!.hull.module;
    const other = api.modulesFor('hull').find((m) => m.cid !== now)!;
    const was = api.allocations(doc.design);
    const r = await call(s, 'swap_module', { slot: 'hull', module: other.cid });
    expect(api.shipReport(doc.design)!.hull.module).toBe(other.cid);
    expect(api.allocations(doc.design)).toEqual(was);
    expect(r.text).toMatch(/Report lines at Q125:\n {2}.*\(was: .*\)/);
    expect(doc.undoLabel).toBe('swap hull module');
    const plant = api.modulesFor('powerPlant')[0]!;
    const msg = await refusal(call(s, 'swap_module', { slot: 'hull', module: plant.cid }));
    expect(msg).toContain(`${plant.name} (${plant.cid}) is a module of another system`);
    for (const m of api.modulesFor('hull')) expect(msg).toContain(`${m.name} (${m.cid})`);
    expect(await refusal(call(s, 'swap_module', { slot: 'hull', module: 'Cardboard Hull' }))).toMatch(/there is no hull module named "Cardboard Hull"; they are /);
    // A slot and a part together are two answers to one question.
    expect(await refusal(call(s, 'swap_module', { slot: 'hull', part: 2, module: plant.cid }))).toMatch(/give a slot or a part, not both/);
  });

  /** A spacecraft with a hull and the named parts (stations and turrets), saved as Ship.SoH and opened; the parts' ids follow in order. */
  async function withParts(names: readonly string[]): Promise<{ s: Session; ids: number[] }> {
    let d = api.applyEdit(api.newDesign('spacecraft', 'Parts'), api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-50, -50, -50], [50, 50, 50])) })).design;
    const ids: number[] = [];
    names.forEach((name, i) => {
      const e = name === 'Turret'
        ? api.addPartOfType('Turret', { faces: api.box([i * 8, 0, 0], [i * 8 + 4, 6, 8]) }, {}, { group: 'Gun' })
        : api.addPartOfType(name, { at: [i * 6 - 12, 10, -45], facing: [0, -1, 0] }, {}, { group: 'Bridge' });
      d = api.applyEdit(d, e).design;
      ids.push(d.parts.at(-1)!.id);
    });
    writeFileSync(join(root, 'Ship.SoH'), api.saveDesign(d));
    const s = new Session(rootedFiles(root));
    await call(s, 'open_design', { path: 'Ship.SoH' });
    return { s, ids };
  }

  it('swap_module with part swaps a station, console or turret as one undo step, by name or id', async () => {
    const { s, ids } = await withParts(['StationFireControl', 'Turret']);
    const doc = s.requireDoc('t');
    const [bay, turret] = ids as [number, number];
    const fits = api.partModule(doc.design, bay)!.fits;
    const r = await call(s, 'swap_module', { part: bay, module: fits[1]!.name });
    expect(api.partModule(doc.design, bay)!.module).toBe(fits[1]!.cid);
    expect(doc.undoLabel).toBe(`swap the module of part ${bay}`);
    expect(r.text).toContain('Report lines at Q125:');
    // By id, on a turret.
    const tfit = api.partModule(doc.design, turret)!.fits[0]!;
    await call(s, 'swap_module', { part: turret, module: tfit.cid });
    expect(api.partModule(doc.design, turret)!.module).toBe(tfit.cid);
    // One undo takes back the last step only.
    await s.requireDoc('t').undo();
    expect(api.partModule(doc.design, turret)!.module).toBe(0);
    expect(api.partModule(doc.design, bay)!.module).toBe(fits[1]!.cid);
  });

  it('swap_module with part refuses a part with no module to pick, a module of another system, and a part that is not there', async () => {
    const { s, ids } = await withParts(['StationFireControl', 'StationHelm']);
    const [bay, helm] = ids as [number, number];
    const before = api.saveDesign(s.requireDoc('t').design);
    const power = api.modulesFor('powerPlant')[0]!;
    expect(await refusal(call(s, 'swap_module', { part: helm, module: power.cid }))).toMatch(/holds no module you can choose.*Nothing was changed\./);
    expect(await refusal(call(s, 'swap_module', { part: bay, module: power.cid }))).toContain('is a module of another system');
    expect(await refusal(call(s, 'swap_module', { part: bay, module: 'Cardboard Cannon' }))).toMatch(/has no module named "Cardboard Cannon"; its modules are /);
    expect(await refusal(call(s, 'swap_module', { part: 4000, module: power.cid }))).toMatch(/the design has no part 4000/);
    expect(await refusal(call(s, 'list_modules', { part: helm }))).toMatch(/holds no module you can choose/);
    expect(api.saveDesign(s.requireDoc('t').design)).toEqual(before);
    expect(s.requireDoc('t').undoLabel).toBeNull();
  });

  it('swap_module with part and dry_run changes nothing, and says what the swap would do to the checks', async () => {
    const { s, ids } = await withParts(['StationFireControl']);
    const doc = s.requireDoc('t');
    const before = { bytes: doc.save(), companion: api.writeCompanion(doc.companion) };
    const fit = api.partModule(doc.design, ids[0]!)!.fits[2]!;
    const r = await call(s, 'swap_module', { part: ids[0]!, module: fit.cid, dry_run: true });
    expect(r.text.split('\n')[0]).toBe(`Dry run, nothing is changed. Swapping the module of part ${ids[0]} (${api.partReference(doc.design.parts.find((p) => p.id === ids[0])!.type).title}) to ${fit.name} would give:`);
    expect(r.text).toMatch(/Report lines at Q125:/);
    expect(r.text).toMatch(/Starts: |Clears: |No check starts or clears\./);
    expect({ bytes: doc.save(), companion: api.writeCompanion(doc.companion) }).toEqual(before);
    expect(doc.undoLabel).toBeNull();
  });

  it('the second shield station says the ship uses the first, in list_modules and swap_module', async () => {
    const { s, ids } = await withParts(['StationShield', 'StationShield']);
    const [first, second] = ids as [number, number];
    const fit = api.partModule(s.requireDoc('t').design, second)!.fits[0]!;
    const listed = await call(s, 'list_modules', { part: second });
    expect(listed.text).toContain(`Part ${second} isn't the one the ship uses for shields; part ${first} is, so a swap here changes nothing yet`);
    const r = await call(s, 'swap_module', { part: second, module: fit.cid });
    expect(r.text).toContain(`part ${first} is`);
    expect(api.partModule(s.requireDoc('t').design, second)!.module).toBe(fit.cid);
    const firstList = await call(s, 'list_modules', { part: first });
    expect(firstList.text).not.toContain('changes nothing yet');
  });

  it('list_modules with part lists what fits it, the fitted one marked, and none fitted on a new part', async () => {
    const { s, ids } = await withParts(['StationFireControl']);
    const r = await call(s, 'list_modules', { part: ids[0]! });
    const pm = api.partModule(s.requireDoc('t').design, ids[0]!)!;
    for (const m of pm.fits) expect(r.text).toContain(`- ${m.name} (${m.cid}): `);
    expect(r.text).toContain('Fitted now: none.');
    await call(s, 'swap_module', { part: ids[0]!, module: pm.fits[0]!.cid });
    expect((await call(s, 'list_modules', { part: ids[0]! })).text).toContain(`(${pm.fits[0]!.cid}): fitted now.`);
    expect(await refusal(call(s, 'list_modules', { part: ids[0]!, slot: 'hull' }))).toMatch(/give a slot or a part, not both/);
  });

  it('list_crew_roles says who crews the ship, names the station a missing flight job needs, and reads no officer as optional', async () => {
    const { s } = await withParts(['StationHelm']);
    const r = await call(s, 'list_crew_roles', {});
    expect(r.text).toContain('Flies itself: no. No station for navigator, engineer; add a Navigator Station, an Engineer Station.');
    expect(r.text).toContain('Officer: optional, none yet.');
    expect(r.text).not.toMatch(/\b(add|more|extra)\b[^\n]{0,24}\b(berths?|beds?)\b/i);
    expect(r.text).toMatch(/Helm: part \d+, Helm Station/);
    expect(r.text).toContain('Bays crewed: 0 of 0.');
    expect(s.requireDoc('t').undoLabel).toBeNull();
    // With the three flight stations the line says what is true of reach, not of what is missing.
    const full = await withParts(['StationHelm', 'StationNavigator', 'StationEngineer']);
    const f = await call(full.s, 'list_crew_roles', {});
    expect(f.text).not.toContain('No station for');
    expect(f.text).toMatch(/^Flies itself: (yes|no)/);
  });


  it('list_modules lists the modules of a slot, the fitted one marked', async () => {
    const { s } = await opened();
    const now = api.shipReport(s.requireDoc('t').design)!.powerPlant.module;
    const r = await call(s, 'list_modules', { slot: 'powerPlant' });
    expect(r.text.split('\n')[0]).toBe('The powerPlant modules, at Q125:');
    for (const m of api.modulesFor('powerPlant')) expect(r.text).toContain(`- ${m.name} (${m.cid}): `);
    expect(r.text).toContain(`(${now}): fitted now.`);
    expect(await refusal(call(s, 'list_modules', { slot: 'bridge' }))).toMatch(/there is no slot "bridge"/);
    expect(s.requireDoc('t').undoLabel).toBeNull();
  });

  it('fit_volumes fits them to the hull as one undo step', async () => {
    const { s, V } = await opened();
    await call(s, 'fit_volumes');
    expect(m3Of(s, 'framework')).toBe(V);
    expect(s.requireDoc('t').undoLabel).toBe('fit volumes');
  });

  it('a raw patch over the hull says by how much', async () => {
    const { s, V } = await opened();
    const r = await call(s, 'set_design_properties', { patch: { props: { fuel: V + 500 } } });
    // Applied as given.
    expect(m3Of(s, 'fuel')).toBe(V + 500);
    expect(r.text).toContain(`The volumes now add up to ${g(V + 500)} m³, ${g(500)} m³ more than the hull volume of ${g(V)} m³. Drydock's Finalize refuses that. set_volumes or fit_volumes brings them back within it by the game's rule.`);
    expect(r.delta!.added.map((p) => p.id)).toContain('volumes-over-hull');
    // A patch that fits says nothing of it.
    expect((await call(s, 'set_design_properties', { patch: { props: { fuel: 10 } } })).text).not.toContain('add up to');
  });

  it('get_design_summary ends its systems line with the pointer to systems_report', async () => {
    const { s } = await opened();
    const r = await call(s, 'get_design_summary');
    expect(r.text).toMatch(/Systems: numbers at the chosen quality Q125; Min Quality \d+; volumes allocated 0 m3\. systems_report gives the full report\./);
  });
});

describe('save_design', () => {
  it('writes the measured hull volume with no undo step', async () => {
    const { s, V } = await opened();
    expect(api.shipReport(s.requireDoc('t').design)!.storedHullVolume).toBe(0);
    await call(s, 'save_design');
    const saved = api.loadDesign(new Uint8Array(readFileSync(join(root, 'Ship.SoH'))));
    expect(api.shipReport(saved)!.storedHullVolume).toBe(V);
    expect(s.requireDoc('t').undoLabel).toBeNull();
    expect(s.unsaved).toBe(false);
  });

  it('refuses to save over a file changed on disk since it was opened, unless told to replace it', async () => {
    const { s } = await opened();
    await call(s, 'set_parts_quality', { quality: 200 });
    const theirs = api.saveDesign(api.newDesign('spacecraft', 'Theirs'));
    writeFileSync(join(root, 'Ship.SoH'), theirs);
    const msg = await refusal(call(s, 'save_design'));
    expect(msg).toBe(`save_design: ${join(root, 'Ship.SoH')} was changed outside Drydock since the design was opened or last saved, so it wasn't saved over: saving now would replace those changes. Call save_design again with replace_changed: true to save over them, or give another path. Nothing was written.`);
    expect(new Uint8Array(readFileSync(join(root, 'Ship.SoH')))).toEqual(theirs);
    expect(s.unsaved).toBe(true);
    // Another path is fine, and so is the same one when told.
    await call(s, 'save_design', { path: 'Ship.SoH', replace_changed: true });
    expect(api.loadDesign(new Uint8Array(readFileSync(join(root, 'Ship.SoH')))).name).toBe('Tender');
    // After its own save the file is its own again: the next save needs nothing.
    await call(s, 'set_parts_quality', { quality: 210 });
    await call(s, 'save_design');
    expect(s.unsaved).toBe(false);
  });

  it("refuses with the reason when the design's file can't be read to compare, and writes nothing; a file that is gone is saved again", async () => {
    const { s } = await opened();
    await call(s, 'set_parts_quality', { quality: 200 });
    const before = new Uint8Array(readFileSync(join(root, 'Ship.SoH')));
    const read = s.files.read.bind(s.files);
    s.files.read = async (p, o) => (s.files.sameFile(p, 'Ship.SoH') ? Promise.reject(new FileRefused('Ship.SoH could not be read (EBUSY)')) : read(p, o));
    const msg = await refusal(call(s, 'save_design'));
    expect(msg).toBe(`save_design: Drydock couldn't read ${join(root, 'Ship.SoH')} to see whether another program changed it, so it wasn't saved over: Ship.SoH could not be read (EBUSY). Try again once it can be read, or give another path. Nothing was written.`);
    expect(new Uint8Array(readFileSync(join(root, 'Ship.SoH')))).toEqual(before);
    expect(s.unsaved).toBe(true);
    s.files.read = read;
    rmSync(join(root, 'Ship.SoH'));
    await call(s, 'save_design');
    expect(api.loadDesign(new Uint8Array(readFileSync(join(root, 'Ship.SoH')))).name).toBe('Tender');
    expect(s.unsaved).toBe(false);
  });
});

describe('move_turret_piece', () => {
  it("moves one piece of a turret as one undo step, names the four pieces in its schema, and refuses another", async () => {
    const { s } = await opened();
    await call(s, 'add_part_of_type', { type: 'Turret', geom: { faces: api.box([60, 60, 0], [62, 62, 2]) } });
    const doc = (): api.Design => s.requireDoc('t').design;
    const turret = doc().parts.find((p) => p.type === api.PART_TYPES.Turret)!.id;
    const bytes = (): string => Buffer.from(api.saveDesign(doc())).toString('hex');
    const t = tool('move_turret_piece');
    expect((t.inputSchema.properties as Record<string, { enum?: unknown }>).piece!.enum).toEqual(['base', 'gun', 'screen', 'gunner']);
    const before = bytes();
    const others = doc().parts.filter((p) => p.id !== turret);
    const r = await call(s, 'move_turret_piece', { id: turret, piece: 'gun', matrix: api.translation([0, 0, 1]) });
    expect(r.text.split('\n')[0]).toBe('move turret piece: 1 part changed.');
    expect(bytes()).not.toBe(before);
    for (const p of others) expect(doc().parts.find((q) => q.id === p.id)).toEqual(p);
    await call(s, 'undo');
    expect(bytes()).toBe(before);
    expect(await refusal(call(s, 'move_turret_piece', { id: turret, piece: 'screen', matrix: api.translation([0, 0, 1]) })))
      .toBe(`move_turret_piece: can't move the gunner screen of part ${turret}: it has no gunner screen. Nothing was changed.`);
    expect(bytes()).toBe(before);
  });
});
