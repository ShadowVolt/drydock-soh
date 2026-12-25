// SPDX-License-Identifier: MIT
// The finished ship's looks and checks, written to out/newgate/phase3/. Ported renderer, Preview look, dark background.
// Run: npx tsx src/cli/newgate/finish-looks.ts [report|looks] [views] [folder] [--smooth] [--version 13]
// With --version 13 the design is named "Marram Light (V13)" (the hull lettering stays MARRAM LIGHT).
// With --smooth, the finished ship's hull, mesh and room parts are smoothed (smooth.ts) before anything is saved,
// checked or drawn. The V13 build is `finish-looks.ts build x v13 --smooth` (`build` runs neither the report nor the looks).
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { checkDesign, explainProblem, fitReport, hullVolume, operatorNotes, pathGraph, render, saveDesign, viewCone, type RenderOptions, type Vec3 } from '@drydock-soh/core/api';
import { finishShip } from './finish';
import { smoothShip } from './smooth';
import { DECK, EYE, FTL_MODULE, PAD, SCALE } from './ship';
import { splitVersion } from './version';

// The cameras and walk ends are placed in the drawing's feet; the ship is built to them and then scaled by SCALE, so
// each is scaled with it (as looks.ts does).
const sc = (p: Vec3): Vec3 => [p[0] * SCALE, p[1] * SCALE, p[2] * SCALE];

const smooth = process.argv.includes('--smooth');
const { version, rest } = splitVersion(process.argv.slice(2));
const args = rest.filter((a) => a !== '--smooth');
const only = args[0];
/** With `looks`: only the views whose names start with one of these (comma-separated), into this folder under out/newgate. */
const pick = args[1]?.split(','), into = args[2];
const out = resolve(import.meta.dirname, '../../../../../out/newgate', into ?? 'phase3');
mkdirSync(out, { recursive: true });
const t0 = Date.now();
const s = finishShip({ version });
const smoothed = smooth ? smoothShip(s.design) : null;
const d = smoothed?.design ?? s.design;
console.log(`finished in ${Date.now() - t0} ms`);
for (const l of s.finish) console.log(l);
if (smoothed) console.log(`smoothed ${smoothed.parts.length} hull, mesh and room parts: ${smoothed.parts.join(', ')}`);
const bytes = saveDesign(d);
writeFileSync(resolve(out, 'marram-light.SoH'), bytes);
console.log(`file: ${bytes.length} bytes`);

if (!only || only === 'report') {
  for (const l of s.log.filter((x) => x.startsWith('REFUSED'))) console.log(`build ${l.slice(0, 200)}`);
  console.log('fit:', JSON.stringify(fitReport(d)).slice(0, 900));
  const v = hullVolume(d) ?? 0;
  console.log(`hull volume ${v.toFixed(0)} m3: the volume the game uses at Finalize (the least of box, voxels and silhouettes).`);
  console.log(`FTL: one Warp 1 drive (module ${FTL_MODULE}). Volumes given: ${JSON.stringify(s.volumes)}; warp: ${JSON.stringify(s.warp)}`);
  // Walks measured along the design's own walk-path segments (pathGraph, doors open), shortest way node to node, plus
  // the straight step from each end to its nearest node; 5 ft/s is the default avatar's walk (OpenShoresMain@5972fc2 src/lib/data/biology/dhdna.cpp:905).
  {
    const g = pathGraph(d, { doors: 'open', gear: 'extended', canUnlockDoors: true });
    const len = (a: Vec3, b: Vec3): number => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    const nearest = (p: Vec3): number => g.nodes.reduce((best, n) => (len(n.at, p) < len(g.nodes[best]!.at, p) ? n.id : best), 0);
    const walk = (what: string, from: Vec3, to: Vec3): void => {
      const a = nearest(from), b = nearest(to);
      const dist = g.nodes.map(() => Infinity); dist[a] = 0;
      const done = new Set<number>();
      for (;;) {
        let u = -1;
        for (let i = 0; i < dist.length; i++) if (!done.has(i) && dist[i]! < Infinity && (u < 0 || dist[i]! < dist[u]!)) u = i;
        if (u < 0) break;
        done.add(u);
        for (const si of g.nodes[u]!.segments) { const sg = g.segments[si]!; const v = sg.a === u ? sg.b : sg.a; const nd = dist[u]! + len(g.nodes[u]!.at, g.nodes[v]!.at); if (nd < dist[v]!) dist[v] = nd; }
      }
      const off = len(from, g.nodes[a]!.at) + len(to, g.nodes[b]!.at);
      console.log(dist[b]! < Infinity ? `walk ${what}: ${dist[b]!.toFixed(1)} ft along the paths + ${off.toFixed(1)} ft to and from the nearest nodes = ${(dist[b]! + off).toFixed(1)} ft, ${((dist[b]! + off) / 5).toFixed(1)} s` : `walk ${what}: the paths don't join node ${a} to node ${b}; no time given`);
    };
    const seat = (k: string): Vec3 => { const e = s.eyes[k]; return e ? [e[0], e[1], DECK * SCALE] : sc([0, 0, DECK]); };
    console.log(`walk paths: ${g.nodes.length} nodes, ${g.segments.length} segments (doors open). The stair outside is not in the network.`);
    walk('pad to command', sc(PAD), seat('command')); walk('pad to helm', sc(PAD), seat('helm'));
    walk('hatch sill to helm', sc([-10.9, -4.2, DECK]), seat('helm')); walk('hatch sill to command', sc([-10.9, -4.2, DECK]), seat('command'));
  }
  for (const k of ['helm', 'navigator', 'command']) {
    const e = s.eyes[k]; if (!e) continue;
    const c = viewCone(d, e, { aim: [0, 1, 0] });
    console.log(`cone ${k}: ahead ${c.ahead}, left ${c.left}, right ${c.right}, up ${c.up}, down ${c.down}, share ${c.share.toFixed(3)}`);
  }
  const notes = operatorNotes(d);
  console.log(`operatorNotes: ${notes.length}`);
  for (const n of notes) console.log('  operator:', explainProblem(n).split('\n')[0]);
  const c = checkDesign(d);
  console.log(`checkDesign: ${c.problems.length} problems`);
  for (const p of c.problems) console.log(`  ${p.severity} ${p.id}: ${explainProblem(p).replace(/\n/g, ' | ').slice(0, 260)}`);
}
if (!only || only === 'looks') {
  const base = { look: 'preview', background: 'dark', labels: false } as const;
  const flying = { doors: 'closed', gear: 'retracted', canUnlockDoors: true } as const;
  const landed = { doors: 'open', gear: 'extended', canUnlockDoors: true } as const;
  const save = (name: string, o: RenderOptions): void => {
    if (pick && !pick.some((p) => name.startsWith(p))) return;
    const v = o.view;
    const view = v && typeof v === 'object' && 'eye' in v ? { ...v, eye: sc(v.eye as Vec3), target: sc(v.target as Vec3) } : v;
    try { writeFileSync(resolve(out, `${name}.png`), render(d, { ...base, ...o, view } as RenderOptions)); } catch (e) { console.log(`look ${name}: ${(e as Error).message.slice(0, 200)}`); }
  };
  const standing = DECK + 5.25;
  /** A seat's eye in the drawing's feet (the finished ship's eyes are scaled). */
  const eye = (k: string): Vec3 => { const e = s.eyes[k]; return e ? [e[0] / SCALE, e[1] / SCALE, e[2] / SCALE] : [0, 28, EYE]; };
  save('01-outside-three-quarter', { view: 'three-quarter', size: 1000, state: flying });
  save('04-outside-rear', { view: 'three-quarter-rear', size: 1000, state: flying });
  save('05-outside-left', { view: 'left', size: 1000, state: flying });
  save('06-landed-hatch', { view: { eye: [-15, -78, 7], target: [-9, -6, 3] }, size: 1000, state: landed });
  for (const pp of [false, true]) {
    const tag = pp ? '-pp' : '';
    save(`02-cockpit-from-door${tag}`, { view: { eye: [0, 23.4, standing], target: [0, 38, 7.5] }, size: 900, state: landed, roomLight: true, perPixelLighting: pp });
    save(`03-cabin-from-pad${tag}`, { view: { eye: [0, PAD[1], standing + 0.14], target: [0, 30, 7] }, size: 900, state: landed, roomLight: true, perPixelLighting: pp });
    save(`07-seat-helm${tag}`, { view: { eye: eye('helm'), target: [3, 45, EYE - 0.6] }, size: 900, state: landed, roomLight: true, perPixelLighting: pp });
    save(`08-seat-command${tag}`, { view: { eye: eye('command'), target: [0, 45, EYE - 0.4] }, size: 900, state: landed, roomLight: true, perPixelLighting: pp });
    save(`09-door-from-cabin${tag}`, { view: { eye: [0, 10, standing], target: [0, 22, DECK + 4] }, size: 700, state: flying, roomLight: true, perPixelLighting: pp });
    // The cockpit's wall from the cabin side (its panels round the bulkhead door), and the wing walls' ledges.
    save(`10-cockpit-wall-from-cabin${tag}`, { view: { eye: [0, 10, standing], target: [0, 21.7, 7.5] }, size: 800, state: flying, roomLight: true, perPixelLighting: pp });
    save(`11-cockpit-wall-from-cabin-port${tag}`, { view: { eye: [6, 12, standing], target: [-6, 21.7, 7] }, size: 800, state: flying, roomLight: true, perPixelLighting: pp });
    save(`12-wing-ledge-starboard${tag}`, { view: { eye: [4.5, 4, standing], target: [7.8, 7.75, DECK + 3.3] }, size: 800, state: flying, roomLight: true, perPixelLighting: pp });
    save(`13-wing-ledge-port${tag}`, { view: { eye: [-4.5, 4, standing], target: [-7.8, 7.75, DECK + 3.3] }, size: 800, state: flying, roomLight: true, perPixelLighting: pp });
    // The cockpit's raked walls round the cheek panes and the leaning strips over its side walls, from the command seat.
    save(`14-raked-wall-port-from-command${tag}`, { view: { eye: eye('command'), target: [-10.7, 34.6, 8.2] }, size: 900, state: flying, roomLight: true, perPixelLighting: pp });
    save(`15-raked-wall-starboard-from-command${tag}`, { view: { eye: eye('command'), target: [10.7, 34.6, 8.2] }, size: 900, state: flying, roomLight: true, perPixelLighting: pp });
    save(`16-lean-strip-port-from-command${tag}`, { view: { eye: eye('command'), target: [-13, 26.5, 11.6] }, size: 900, state: flying, roomLight: true, perPixelLighting: pp });
  }
  // The port hatch from outside, shut: its plating against the transom's round it.
  save('17-hatch-shut-from-aft', { view: { eye: [-16, -30, 9], target: [-10.9, -5.8, 6.6] }, size: 1000, state: flying });
  save('18-hatch-shut-close', { view: { eye: [-12.5, -17, 7.5], target: [-10.9, -5.8, 6.6] }, size: 1000, state: flying });
}
