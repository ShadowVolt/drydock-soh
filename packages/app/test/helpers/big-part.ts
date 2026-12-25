// SPDX-License-Identifier: MIT
// A design with one flat Mesh part of nx by ny quads: a part as large as the biggest a design is likely to hold, for the
// UV displays' time budgets (a quad is a face with two triangles).
import * as api from '@drydock-soh/core/api';

export function bigPart(nx: number, ny: number): { d: api.Design; part: number; faces: number } {
  const vs: [number, number, number][] = [];
  for (let y = 0; y <= ny; y++) for (let x = 0; x <= nx; x++) vs.push([x, y, 0]);
  const quads: number[][] = [];
  for (let y = 0; y < ny; y++) for (let x = 0; x < nx; x++) quads.push([y * (nx + 1) + x, y * (nx + 1) + x + 1, (y + 1) * (nx + 1) + x + 1, (y + 1) * (nx + 1) + x]);
  const d = api.applyEdit(api.newDesign('spacecraft', 'Big'), api.addPartOfType('Mesh', { faces: api.mesh(vs, quads) })).design;
  return { d, part: d.parts.at(-1)!.id, faces: nx * ny };
}
