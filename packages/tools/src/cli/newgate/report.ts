// SPDX-License-Identifier: MIT
// Builds the ship and prints what the tool says of it: refusals, fit, sight cones, walks, door and gear states, the
// wrap of each hull part, the hull's open edges, the FTL sums, operator notes, problems, counts.
// Run: npx tsx src/cli/newgate/report.ts [wrap]
import {
  checkDesign, explainProblem, facesOf, fitReport, hullVolume, isInsideHull, nonPlanarFaces, openEdges, operatorNotes, partTypeName, route,
  uvReport, viewCone, type Vec3,
} from '@drydock-soh/core/api';
import { buildShip, DECK, GROUND, PAD } from './ship';

const t0 = Date.now();
const s = buildShip();
const d = s.design;
console.log(`built in ${Date.now() - t0} ms; ${d.parts.length} parts`);
for (const l of s.log) console.log(l.slice(0, 400));
const by = new Map<string, [number, number, number]>();
for (const p of d.parts) {
  const k = partTypeName(p.type);
  const states = k === 'Door' || k === 'LandingGear' ? Array.from({ length: 11 }, (_, i) => { try { return facesOf(d, p.id, i); } catch { return null; } }) : null;
  const f = states ? states.flatMap((x) => x ?? []) : p.faces ?? [];
  const e = by.get(k) ?? [0, 0, 0];
  by.set(k, [e[0] + 1, e[1] + f.length, e[2] + f.reduce((n, x) => n + x.tris.length, 0)]);
  if (states) console.log(`${k} ${p.id}: faces in states 0 to 10: ${states.map((x) => (x ? x.length : '-')).join(' ')}`);
  if ((k === 'Hull' || k === 'RoomVoid' || k === 'HullVoid') && (openEdges(f).length || nonPlanarFaces(f).length)) console.log(`${k} ${p.id}: ${openEdges(f).length} open edges, ${nonPlanarFaces(f).length} not flat`);
}
for (const [k, v] of by) console.log(`${k}: ${v[0]} parts, ${v[1]} faces, ${v[2]} triangles`);

// The hull's open edges: where they are, and how long.
{
  const hull = d.parts.find((p) => p.id === s.ids.hull);
  const open = openEdges(hull?.faces ?? []);
  const len = (e: { a: Vec3; b: Vec3 }): number => Math.hypot(e.a[0] - e.b[0], e.a[1] - e.b[1], e.a[2] - e.b[2]);
  const where = (p: Vec3): string => (p[1] > 30 ? 'canopy' : p[1] < -4 && p[1] > -6.5 ? 'transom' : p[2] > 6 ? 'crown wall' : 'belly');
  const groups = new Map<string, { n: number; ft: number; longest: number }>();
  for (const e of open) { const k = where(e.a); const g = groups.get(k) ?? { n: 0, ft: 0, longest: 0 }; g.n++; g.ft += len(e); g.longest = Math.max(g.longest, len(e)); groups.set(k, g); }
  for (const [k, g] of groups) console.log(`open edges, ${k}: ${g.n}, ${g.ft.toFixed(2)} ft in all, longest ${g.longest.toFixed(3)} ft`);
  for (const e of open.slice(0, 40)) console.log(`  open ${e.a.map((x) => x.toFixed(3)).join(',')} -> ${e.b.map((x) => x.toFixed(3)).join(',')} (${len(e).toFixed(3)} ft)`);
}

for (const room of ['cockpit', 'cabin', 'apse']) {
  const p = d.parts.find((x) => x.id === s.ids[room]);
  const pts = (p?.faces ?? []).flatMap((f) => f.tris.flat().map((v) => v.pos));
  console.log(`${room}: ${pts.length} corners, ${pts.filter((q) => !isInsideHull(d, q)).length} outside the skin`);
}
console.log('fit:', JSON.stringify(fitReport(d)).slice(0, 1500));
for (const [k, eye] of Object.entries(s.eyes)) {
  const aim: Vec3 = k === 'engineer' ? [-1, 0, 0] : k === 'command2' ? [1, 0, 0] : [0, 1, 0];
  const c = viewCone(d, eye, { aim });
  console.log(`cone ${k} ahead=${c.ahead} L${c.left} R${c.right} U${c.up} D${c.down} farthest ${JSON.stringify(c.farthest)} share ${c.share.toFixed(3)}`);
}
// Walks along the generated paths, at the default avatar's 5 ft/s (OpenShoresMain@5972fc2 src/lib/data/biology/dhdna.cpp:905).
{
  const landed = { doors: 'open', gear: 'extended', canUnlockDoors: true } as const;
  const walk = (what: string, from: Vec3, to: Vec3): void => {
    const r = route(d, from, to, landed);
    let ft = 0;
    for (let i = 0; i + 1 < r.points.length; i++) { const a = r.points[i], b = r.points[i + 1]; if (a && b) ft += Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]); }
    console.log(`walk ${what}: ${r.ok ? 'ok' : 'NO ROUTE'}, ${ft.toFixed(1)} ft along the paths, ${(ft / 5).toFixed(1)} s; straight ${Math.hypot(from[0] - to[0], from[1] - to[1]).toFixed(1)} ft`);
  };
  const seat = (k: string): Vec3 => { const e = s.eyes[k]; return e ? [e[0], e[1], DECK] : [0, 0, DECK]; };
  walk('pad to command', PAD, seat('command'));
  walk('pad to helm', PAD, seat('helm'));
  walk('hatch sill to helm', [-10.9, -4.2, DECK], seat('helm'));
  walk('hatch sill to command', [-10.9, -4.2, DECK], seat('command'));
  walk('command to designer station', seat('command'), [9, 18.4, DECK]);
  console.log(`stair: ${s.stair.lengthFt.toFixed(1)} ft at ${s.stair.pitchDeg} degrees, foot at y ${s.stair.footY.toFixed(1)} on the ground (z ${GROUND.toFixed(1)}), x ${s.stair.x0.toFixed(1)} to ${s.stair.x1.toFixed(1)}`);
}

// FTL: what the hull asks of a drive and its capacitor (CalcFTLDriveUnitsToEngage, OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:5057-5063;
// MaxCapacitorFTLSetting, OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2466-2676; quality boost 0.9 at quality 1, OpenShoresMain@5972fc2 src/lib/util/audef.h:2193).
{
  const CF = 35.3147;
  const need = (v: number): { drive: number; cap: number } => {
    const units = Math.pow(0.75 * v * CF * Math.PI, 1 / 3) * 256;
    return { drive: Math.ceil(units / CF), cap: Math.ceil(((-0.5 + units / 256) / 0.9 / 0.9) * 256 / CF) };
  };
  const v = hullVolume(d) ?? 0, n = need(v);
  const used = Object.values(s.volumes).reduce((a, b) => a + b, 0);
  console.log(`FTL: hull ${v.toFixed(0)} m3 needs a drive of ${n.drive} m3 and a capacitor of ${n.cap} m3; given ${JSON.stringify(s.volumes)}, ${used} m3 in all, ${(v - used).toFixed(0)} left to the skeleton`);
  for (const hv of [413, 600, 735, 800, 991, 1100, 1317, 1500, 1700, 2000]) { const q = need(hv); console.log(`  hull ${hv}: drive ${q.drive}, capacitor ${q.cap}, both ${q.drive + q.cap}, left for all else with one drive ${hv - q.drive - q.cap}, with two ${hv - 2 * q.drive - q.cap}`); }
}

// Sustained warp: one cycle's recharge against one firing (sizeSystems in ship.ts; OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:4260-4361, OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:4591-4616).
{
  const w = s.warp;
  console.log(`warp sustained: firing ${w.firing.toFixed(1)} at boost 0.9 (${w.firingAtQuality.toFixed(1)} at the drive's quality), recharge ${w.recharge.toFixed(1)} per ${49} s from a ${w.powerPlant} m3 plant at 75% less ${w.standing.toFixed(4)}/s standing; capacitor ${w.capacitorMax.toFixed(1)}: ${w.recharge >= w.firing ? 'HOLDS' : 'DROPS'}${w.capacitorMax < w.firing ? ' (the capacitor holds less than one firing at boost 0.9)' : ''}`);
}

// The wrap as it stands on the finished ship (the builder wraps each hull part before cutting it: see its WRAP lines).
for (const p of d.parts.filter((x) => partTypeName(x.type) === 'Hull')) {
  const r = uvReport(d, [{ part: p.id }], 512);
  console.log(`finished ${p.id} (${Object.entries(s.ids).find(([, v]) => v === p.id)?.[0]}): faces ${r.faces}, skipped ${r.skipped.length}, stretch mean ${r.stretch.toFixed(3)} worst ${r.maxStretch.toFixed(2)}, breaks ${r.allBreaks.count} over ${r.allBreaks.lengthFt.toFixed(1)} ft, gentle ${r.allBreaks.gentle} over ${r.allBreaks.gentleFt.toFixed(1)} ft`);
}

for (const n of operatorNotes(d)) console.log('operator:', explainProblem(n).split('\n')[0]);
const c = checkDesign(d);
for (const p of c.problems) console.log(`${p.severity} ${p.id}: ${explainProblem(p).replace(/\n/g, ' | ').slice(0, 300)}`);
console.log(`hull volume ${c.report?.hullVolume} m3`);
