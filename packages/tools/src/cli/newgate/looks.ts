// SPDX-License-Identifier: MIT
// The built ship's looks, written to out/newgate/: flying and landed, six sides and two three-quarters, the hatch and
// the bulkhead door in their states, every seat and every room from a person's eye with per-pixel light off and on,
// and flat cutaways. Ported renderer, Preview look, dark background.
// Run: npx tsx src/cli/newgate/looks.ts [tag] [outside|inside|doors] [--version 13]
// With --version 13 the design is named "Marram Light (V13)" (the hull lettering stays MARRAM LIGHT).
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { contactSheet, render, saveDesign, type RenderOptions, type Vec3, type ViewName } from '@drydock-soh/core/api';
import { buildShip, DECK, EYE, GROUND, PAD, SCALE } from './ship';
import { splitVersion } from './version';

const VIEWS: readonly ViewName[] = ['front', 'back', 'left', 'right', 'top', 'bottom', 'three-quarter', 'three-quarter-rear'];
const { version, rest } = splitVersion(process.argv.slice(2));
const tag = rest[0] ?? 'ship';
const only = rest[1];
const out = resolve(import.meta.dirname, '../../../../../out/newgate');
mkdirSync(out, { recursive: true });

const s = buildShip({ version });
const d = s.design;
writeFileSync(resolve(out, `${tag}.SoH`), saveDesign(d));
const base = { look: 'preview', background: 'dark', labels: false } as const;
const flying = { doors: 'closed', gear: 'retracted', canUnlockDoors: true } as const;
const landed = { doors: 'open', gear: 'extended', canUnlockDoors: true } as const;
// The cameras are placed in the drawing's feet; the ship is built to them and then scaled by SCALE, so each custom
// camera is scaled with it.
const sc = (p: Vec3): Vec3 => [p[0] * SCALE, p[1] * SCALE, p[2] * SCALE];
const save = (name: string, o: RenderOptions): void => {
  const v = o.view;
  const view = v && typeof v === 'object' && 'eye' in v ? { ...v, eye: sc(v.eye as Vec3), target: sc(v.target as Vec3) } : v;
  writeFileSync(resolve(out, `${tag}-${name}.png`), render(d, { ...base, ...o, view } as RenderOptions));
};
/** A station's operator's eye in the drawing's feet (seated or standing; scaled in the built ship). */
const stationEye = (k: string): Vec3 => { const e = s.screenEyes[k]; if (!e) throw new Error(`no station ${k}`); return [e[0] / SCALE, e[1] / SCALE, e[2] / SCALE]; };
/** A seat's eye in the drawing's feet (the built ship's eyes are scaled). */
const eyeOf = (k: string): Vec3 => { const e = s.eyes[k]; if (!e) throw new Error(`no seat ${k}`); return [e[0] / SCALE, e[1] / SCALE, e[2] / SCALE]; };
const standing = DECK + 5.25;

if (!only || only === 'outside') {
  writeFileSync(resolve(out, `${tag}-flying-sheet.png`), contactSheet(d, [...VIEWS], { ...base, size: 600, state: flying }));
  writeFileSync(resolve(out, `${tag}-flying-thumbs.png`), contactSheet(d, [...VIEWS], { ...base, size: 100, outlines: false, state: flying }));
  save('flying-left', { view: 'left', size: 1000, state: flying });
  save('flying-three-quarter', { view: 'three-quarter', size: 1000, state: flying });
  save('flying-rear', { view: 'three-quarter-rear', size: 1000, state: flying });
  for (const pp of [false, true]) {
    save(`landed-hatch${pp ? '-pp' : ''}`, { view: { eye: [-15, -78, 7], target: [-9, -6, 3] }, size: 1000, state: landed, perPixelLighting: pp });
    save(`landed-front${pp ? '-pp' : ''}`, { view: { eye: [34, 84, 5], target: [0, 10, 6] }, size: 1000, state: landed, perPixelLighting: pp });
  }
  // A person on the ground at the foot of the stair, looking up it.
  save('ground-at-stair', { view: { eye: [-10.9, s.stair.footY / SCALE - 9, GROUND + 5.25], target: [-10.9, -5, DECK + 2] }, size: 800, state: landed });
  save('landed-belly', { view: { eye: [-30, 40, GROUND + 1.5], target: [0, 8, 0] }, size: 800, state: landed });
  save('cut-top', { view: 'top', cutaway: true, size: 1000, state: flying });
  save('cut-left', { view: 'left', cutaway: true, size: 1000, state: flying });
}
if (!only || only === 'doors') {
  // The hatch from outside and the bulkhead door from the mess, in six of their eleven states.
  for (const k of [0, 2, 4, 6, 8, 10]) {
    save(`hatch-state-${k}`, { view: { eye: [-16.5, -34, GROUND + 5.25], target: [-10.9, -8, 1] }, size: 500, state: { ...landed, doors: 'closed' }, doors: { [s.ids.hatch ?? 0]: k } });
    save(`door-state-${k}`, { view: { eye: [0, 12, standing], target: [0, 22, DECK + 3.6] }, size: 400, state: flying, roomLight: true, doors: { [s.ids.d1 ?? 0]: k } });
  }
  save('hatch-inside-shut', { view: { eye: [-6, 3, standing], target: [-10.9, -4.7, DECK + 3.2] }, size: 600, state: flying, roomLight: true });
}
if (!only || only === 'inside') {
  const eyes: Record<string, { eye: Vec3; target: Vec3 }> = {
    'seat-command': { eye: eyeOf('command'), target: [0, 45, EYE + 1.2] },
    'seat-helm': { eye: eyeOf('helm'), target: [3, 45, EYE + 0.6] },
    'seat-navigator': { eye: eyeOf('navigator'), target: [-3, 45, EYE + 0.6] },
    'seat-engineer': { eye: eyeOf('engineer'), target: [-30, 26, EYE - 0.5] },
    'seat-command2': { eye: eyeOf('command2'), target: [30, 26, EYE - 0.5] },
    'seat-engineer2': { eye: eyeOf('engineer2'), target: [-6.2, 22, EYE - 1.5] },
    // The designer's own operator's eye (screenEyes), not a point near it: the old camera stood 1.1 ft inboard of it.
    'seat-designer': { eye: stationEye('designer'), target: [0, 17, EYE - 1.5] },
    'seat-transporter': { eye: stationEye('transporter'), target: [8.6, -8, DECK + 4.5] },
    'cockpit-from-door': { eye: [0, 23.4, standing], target: [0, 38, 7.5] },
    'command-to-pad': { eye: eyeOf('command'), target: [PAD[0], PAD[1], DECK + 4] },
    'cabin-from-hatch': { eye: [-10.9, -3.4, standing], target: [2, 14, 7] },
    'cabin-from-pad': { eye: [0, PAD[1], standing + 0.14], target: [0, 30, 7] },
    'mess-from-door': { eye: [0, 20.6, standing], target: [0, -8, 6.5] },
    'mess-berths-port': { eye: [3, 12, standing], target: [-13, 13, 6.5] },
    'mess-bench': { eye: [-2, 14, standing], target: [12, 18.6, 6] },
    'lobby-hold': { eye: [4, 3, standing], target: [-13, 3.5, 5.5] },
    'lobby-lockers': { eye: [-4, 2, standing], target: [12, 4, 6] },
    'apse-from-lobby': { eye: [1.5, 4, standing], target: [0, PAD[1], 6] },
  };
  for (const [name, view] of Object.entries(eyes)) {
    for (const pp of [false, true]) save(`eye-${name}${pp ? '-pp' : ''}`, { view, size: 800, state: landed, roomLight: true, perPixelLighting: pp, doors: name.startsWith('seat') ? {} : undefined });
  }
}
console.log('written');
