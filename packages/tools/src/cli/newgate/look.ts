// SPDX-License-Identifier: MIT
// Writes the massing model and its looks to out/newgate/: the .SoH, eight views at 1000 px in the ported renderer on
// a dark background, the same at 100 px, and sheets of both. Run: npx tsx src/cli/newgate/look.ts [tag]
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { checkDesign, contactSheet, nonPlanarFaces, openEdges, partTypeName, render, saveDesign, type ViewName } from '@drydock-soh/core/api';
import { buildMassing } from './massing';

const VIEWS: readonly ViewName[] = ['front', 'back', 'left', 'right', 'top', 'bottom', 'three-quarter', 'three-quarter-rear'];
const tag = process.argv[2] ?? 'massing';
const out = resolve(import.meta.dirname, '../../../../../out/newgate');
mkdirSync(out, { recursive: true });

const d = buildMassing();
writeFileSync(resolve(out, `${tag}.SoH`), saveDesign(d));
const base = { look: 'preview', background: 'dark', labels: false } as const;
for (const view of VIEWS) {
  writeFileSync(resolve(out, `${tag}-${view}.png`), render(d, { ...base, view, size: 1000 }));
  writeFileSync(resolve(out, `${tag}-${view}-100.png`), render(d, { ...base, view, size: 100, outlines: false }));
}
writeFileSync(resolve(out, `${tag}-thumbs.png`), contactSheet(d, [...VIEWS], { ...base, size: 100, outlines: false }));
writeFileSync(resolve(out, `${tag}-sheet.png`), contactSheet(d, [...VIEWS], { ...base, size: 500 }));

let faces = 0, tris = 0;
for (const p of d.parts) {
  const f = p.faces ?? [];
  const t = f.reduce((n, x) => n + x.tris.length, 0);
  faces += f.length; tris += t;
  console.log(`${partTypeName(p.type)} ${p.id}: ${f.length} faces, ${t} triangles, ${openEdges(f).length} open edges, ${nonPlanarFaces(f).length} not flat`);
}
console.log(`total: ${faces} faces, ${tris} triangles`);
const c = checkDesign(d);
console.log(`hull volume ${c.report?.hullVolume ?? '?'} m3; problems: ${c.problems.map((p) => p.id).join(', ') || 'none'}`);
