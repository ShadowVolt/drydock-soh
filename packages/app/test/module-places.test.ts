// SPDX-License-Identifier: MIT
// Where a ship's modules sit (renderer/systems/module-places.ts): at a slider or without one, and by kind where stations differ.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { inListOrder, moduleEdits, modulePlaces, partsOf } from '../src/renderer/systems/module-places';

const own = { hull: 0, cnc: 0, lifeSupport: 0, capacitor: 0, powerPlant: 0, maneuverDrive: 0 };

function built(names: readonly string[]): { d: api.Design; ids: number[] } {
  let d = api.newDesign('spacecraft', 'Places');
  const ids: number[] = [];
  names.forEach((name, i) => {
    d = api.applyEdit(d, api.addPartOfType(name, { at: [i * 6, 12, 2.4], facing: [0, 1, 0] }, {}, { group: 'Bridge' })).design;
    ids.push(d.parts[d.parts.length - 1]!.id);
  });
  return { d, ids };
}

describe('the places of modules', () => {
  it('a drive and a bay each belong to their own slider; a transporter to none', () => {
    const { d, ids } = built(['StationEngineer', 'StationFireControl', 'StationTransporter', 'StationHelm']);
    const parts = modulePlaces(d, own).filter((p) => p.slot === null);
    expect(parts.map((p) => [p.id, p.row])).toEqual([[`ftl:${ids[0]}`, `ftl:${ids[0]}`], [`bay:${ids[1]}`, `bay:${ids[1]}`], ['transporter', null]]);
  });

  it('the section lists them in the order of the sliders, then hull, command, transporter, turrets, and the bays last', () => {
    const { d: stations, ids } = built(['StationFireControl', 'StationTransporter', 'StationEngineer', 'StationShield']);
    const d = api.applyEdit(stations, api.addPartOfType('Turret', { faces: api.box([10, 0, 0], [14, 6, 8]) }, {}, { group: 'Gun' })).design;
    const ftl = `ftl:${ids[2]}` as const, bay = `bay:${ids[0]}` as const;
    const rows = ['framework', 'capacitor', 'lifeSupport', 'maneuverDrive', 'powerPlant', 'shields', ftl, bay] as api.VolumeKey[];
    expect(inListOrder(modulePlaces(d, own), rows).map((p) => p.id)).toEqual(['capacitor', 'lifeSupport', 'maneuverDrive', 'powerPlant', 'shields', ftl, 'hull', 'cnc', 'transporter', 'turret', bay]);
  });

  it('stations that differ are several kinds, and a choice changes one kind or all of them', () => {
    const { d, ids } = built(['StationShield', 'StationShield', 'StationShield']);
    const [a, b] = api.partModule(d, ids[0]!)!.fits;
    const mixed = api.applyEdits(d, [api.setPartModule(ids[0]!, a!.cid), api.setPartModule(ids[1]!, b!.cid), api.setPartModule(ids[2]!, b!.cid)]).design;
    const p = modulePlaces(mixed, own).find((x) => x.id === 'shields')!;
    expect(p.kinds).toEqual([{ cid: a!.cid, parts: [ids[0]] }, { cid: b!.cid, parts: [ids[1], ids[2]] }]);
    expect(partsOf(p, null)).toHaveLength(3);
    expect(moduleEdits(p, b!.cid, a!.cid)).toHaveLength(2);
    expect(moduleEdits(p, null, b!.cid)).toHaveLength(1);
    expect(moduleEdits(p, a!.cid, a!.cid)).toHaveLength(0);
    // The parts named alone, whatever they hold.
    expect(partsOf(p, [ids[1]!])).toEqual([ids[1]]);
    expect(moduleEdits(p, [ids[1]!], a!.cid)).toEqual([api.setPartModule(ids[1]!, a!.cid)]);
  });
});
