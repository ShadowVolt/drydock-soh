// SPDX-License-Identifier: MIT
// The events between two copies of a ship's data (shared/mods/events.ts), by the cases that the hook in the game is tested with too, and that the copies of those cases here are the mods' repository's.
import { existsSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import type { PreviewModContact, PreviewModShip, PreviewModSystem } from '@drydock-soh/core-rs';
import { eventsBetween } from '../src/shared/mods/events';

const here = fileURLToPath(new URL('.', import.meta.url));
const casesDir = join(here, 'mods-cases');

interface PartialState {
  has?: number;
  alert?: number;
  on?: number;
  fitted?: number;
  structure?: number;
  worst_system?: number;
  fuel?: number;
  capacitor?: number;
  shields?: number[];
  sensor_range_ft?: number;
  speed_fps?: number;
  name?: string;
  design?: string;
}

interface RawShipCopy {
  source?: number;
  state?: PartialState;
  systems?: { kind: number; part?: number; left: number }[];
  contacts?: { id: number; kind: number; stance: number; flags: number; at: [number, number, number]; name: string; line: string }[];
}

interface RawEvent {
  kind: number;
  side?: number;
  system?: number;
  part?: number;
  contact?: number;
  value?: number;
}

interface EventFile {
  base: Required<RawShipCopy> & { state: Required<PartialState> };
  cases: { name: string; before: RawShipCopy; after: RawShipCopy; events: RawEvent[]; back?: RawEvent[] }[];
}

function makeShip(base: EventFile['base'], over: RawShipCopy): PreviewModShip {
  const s = { ...base.state, ...over.state };
  const systems: PreviewModSystem[] = (over.systems ?? base.systems).map((x) => ({
    kind: x.kind,
    part: x.part ?? 0,
    left: x.left,
    at: null,
  }));
  const contacts: PreviewModContact[] = (over.contacts ?? base.contacts).map((c) => ({ ...c }));
  return {
    has: s.has,
    alert: s.alert,
    on: s.on,
    fitted: s.fitted,
    structure: s.structure,
    worstSystem: s.worst_system,
    fuel: s.fuel,
    capacitor: s.capacitor,
    shields: [...s.shields],
    sensorRangeFt: s.sensor_range_ft,
    speedFps: s.speed_fps,
    name: s.name,
    design: s.design,
    forward: [0, 1, 0],
    up: [0, 0, 1],
    velocityFps: [0, 0, 0],
    altitudeFt: 0,
    gravityFps2: 0,
    inAtmosphere: false,
    ftlState: 0,
    ftlCharge: 0,
    ftlPowerNeed: 0,
    ftlDest: '',
    targetId: 0,
    targetRangeFt: 0,
    targetShieldAvg: -1,
    targetStance: 0,
    baysTotal: 0,
    baysReady: 0,
    turretsTotal: 0,
    turretsReady: 0,
    incomingMissiles: 0,
    lastHit: null,
    systems,
    stations: [],
    contacts,
    source: (over.source ?? base.source) as 0 | 1 | 2,
    aboard: true,
  };
}

function normalize(e: RawEvent) {
  return {
    kind: e.kind,
    side: e.side ?? 0,
    system: e.system ?? 0,
    part: e.part ?? 0,
    contact: e.contact ?? 0,
    value: e.value ?? 0,
  };
}

describe('events of a ship for mods', () => {
  it('come out as in mods-cases/events.json, `back` too', () => {
    const file = JSON.parse(readFileSync(join(casesDir, 'events.json'), 'utf8')) as EventFile & {
      v11_cases?: readonly {
        readonly name: string;
        readonly before: RawShipCopy;
        readonly after: RawShipCopy & { readonly impact?: { readonly at?: readonly [number, number, number]; readonly shield?: boolean; readonly severity?: number } };
        readonly events: readonly (RawEvent & { readonly at?: readonly [number, number, number]; readonly flags?: number; readonly severity?: number })[];
      }[];
    };
    for (const c of file.cases) {
      const before = makeShip(file.base, c.before);
      const after = makeShip(file.base, c.after);
      expect(eventsBetween(before, after).filter((e) => e.kind <= 12), c.name).toEqual(c.events.map(normalize));
      if (c.back) {
        expect(eventsBetween(after, before).filter((e) => e.kind <= 12), `${c.name} (back)`).toEqual(c.back.map(normalize));
      }
    }
    for (const c of file.v11_cases ?? []) {
      const before = makeShip(file.base, c.before);
      const imp = c.after.impact;
      const baseAfter = makeShip(file.base, c.after);
      const after: PreviewModShip = {
        ...baseAfter,
        incomingMissiles: (c.after.state as Record<string, unknown> | undefined)?.['incoming_missiles'] as number ?? baseAfter.incomingMissiles,
        lastHit: imp
          ? { at: imp.at ? ([imp.at[0], imp.at[1], imp.at[2]] as const) : null, shield: !!imp.shield, severity: imp.severity ?? 0, flags: (imp.at ? 1 : 0) | (imp.shield ? 2 : 0) }
          : null,
      };
      const expected = c.events.map((e) => ({
        ...normalize(e),
        value: expect.closeTo(e.value ?? 0, 5),
        ...(e.at !== undefined ? { at: e.at, flags: e.flags ?? 0, severity: e.severity ?? 0 } : {}),
      }));
      expect(eventsBetween(before, after), c.name).toEqual(expected);
    }
  });
});

describe('the shared cases', () => {
  it("are the same files as in the mods' repository (DRYDOCK_MODS_REPO, else ../drydock-mods beside this one), where that is there; the core's display_tags.json too", () => {
    const repo = process.env['DRYDOCK_MODS_REPO'] || resolve(here, '../../../..', 'drydock-mods');
    if (!existsSync(join(repo, 'cases'))) return;
    for (const name of ['events.json', 'hull.json', 'layout.json', 'ships.json', 'tags.json']) {
      expect(readFileSync(join(casesDir, name), 'utf8'), name).toBe(readFileSync(join(repo, 'cases', name), 'utf8'));
    }
    const coreTags = resolve(here, '../../core-rs/rust/src/interior/display_tags.json');
    if (existsSync(coreTags)) {
      expect(readFileSync(coreTags, 'utf8'), 'display_tags.json').toBe(readFileSync(join(repo, 'cases/tags.json'), 'utf8'));
    }
  });
});
