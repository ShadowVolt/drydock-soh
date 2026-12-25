// SPDX-License-Identifier: MIT
// Builds the hull-tools showcase from its recipe, and, run as a script, saves it and draws it:
//   npx tsx src/cli/hull-showcase/build.ts
// writes, under out/hull-showcase at the repo root, "Hull Tools Showcase.SoH", sheet.png (top, left, front and
// three-quarter views, one-sided as the game draws) and a close-up for each tool, named for the tool.
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import * as api from '@drydock-soh/core/api';
import type { Design } from '@drydock-soh/core/api';
import { showcaseRecipe } from './recipe';

type P3 = [number, number, number];

/** The showcase's name, in the design and in its file's name. */
export const SHOWCASE_NAME = 'Hull Tools Showcase';

/** The showcase: a new spacecraft with the recipe's edits applied. */
export function buildShowcase(): Design {
  return api.applyEdits(api.newDesign('spacecraft', SHOWCASE_NAME), showcaseRecipe()).design;
}

/** What the showcase is checked against: a new spacecraft with one Hull part, a box, and so no problem but those any bare hull has. */
export function hullOnlyBaseline(): Design {
  return api.applyEdit(api.newDesign('spacecraft', 'Hull only'), api.addPartOfType('Hull', { faces: api.box([-4, -4, -2], [4, 4, 2]) })).design;
}

/** A close-up: the file's name (its tool's, with what it shows after it where a tool has two) and the camera. */
interface Closeup {
  readonly name: string;
  readonly eye: P3;
  readonly target: P3;
}

/** One close-up or more for each tool, on the part of the craft that tool made. */
export const CLOSEUPS: readonly Closeup[] = [
  // The body's sections blending from rounded rectangles aft to ovals forward, along its curved spine.
  { name: 'add-section-loft', eye: [8.5, 9, 4.5], target: [0, 2.5, 0.6] },
  // The conduit's two bends, and the pylon along its curved path.
  { name: 'add-section-loft-paths', eye: [5.5, -11.5, 5], target: [2.4, -6.2, 1.6] },
  // The aft end's facets, from the port quarter, where the designer's suns light them.
  { name: 'slice-part', eye: [-6, -17, 4.5], target: [-0.6, -10.6, 0.8] },
  // The chine along the flank, where the intake's floor meets it.
  { name: 'slice-part-chine', eye: [8, -1, -0.6], target: [3.1, -1.1, 0] },
  // The dish pocket and the nose trimmed by intersect; the sensor boss fused in by union.
  { name: 'cut-part', eye: [2.6, 13.6, 3.6], target: [0, 10.2, 0.8] },
  { name: 'cut-part-union', eye: [2.6, -0.2, 3.6], target: [0, -1.6, 2.2] },
  { name: 'add-plates', eye: [4.2, 8.2, 4.4], target: [0, 5.2, 1.6] },
  // The three loops round the nacelle, and the collar pulled out between two of them.
  { name: 'loop-cut', eye: [9.6, -1.2, 3.2], target: [6.4, -3.8, 1.1] },
  // The intake pushed into the flank; the hatch pushed in 2 cm.
  { name: 'push-pull', eye: [7.2, 1.8, 1.7], target: [3.1, -1.1, 0.4] },
  { name: 'push-pull-hatch', eye: [2.2, -0.4, 3.6], target: [0, 1.4, 2] },
  // The aft facets on the body: each one inset, with its border round it.
  { name: 'inset', eye: [-3.4, -14.6, 2.6], target: [-0.2, -10.7, 0.6] },
  // The sensor pod: subdivided, then decimated to half.
  { name: 'subdivide-parts', eye: [-0.8, -5.8, 3.3], target: [1.3, -3.8, 2.2] },
  { name: 'decimate-parts', eye: [1.3, -3.8, 4.6], target: [1.3, -3.8, 2.2] },
  // The port nacelle's intake (the lit side): rims rounded, and the corner where three rounded edges meet.
  { name: 'bevel-edges', eye: [-4.5, 0.6, 0.2], target: [-6, -1.5, 0.9] },
  // The chamfers round the square aft face, where it meets the top facet and the port quarter.
  { name: 'bevel-edges-chamfer', eye: [-2.9, -12.6, 2.4], target: [-1.2, -10.7, 1.05] },
  // The pylon's two joins, from behind and from ahead.
  { name: 'fillet-parts', eye: [5.6, -11.4, 3.2], target: [4.2, -7.2, 0.9] },
  { name: 'fillet-parts-forward', eye: [4.4, -3, 3], target: [4.2, -7.2, 0.9] },
  { name: 'fillet-parts-below', eye: [4.2, -10.6, -1.6], target: [4.2, -7.2, 0.8] },
  // The port vanes, the twin of the starboard ones.
  { name: 'symmetrize-part', eye: [-10.5, -15.5, 3], target: [-6.4, -12.2, 1.1] },
  // The body's seam down the back, and the port intake that followed the starboard one.
  { name: 'with-symmetry', eye: [0, -8.5, 7.5], target: [0, 1, 1.9] },
  { name: 'with-symmetry-port', eye: [-7.2, 1.8, 1.7], target: [-3.1, -1.1, 0.4] },
  { name: 'array-part', eye: [9.6, -15.6, 2.8], target: [6.4, -12.2, 1.1] },
  { name: 'array-part-ribs', eye: [2.4, -7.4, 3.6], target: [0, -4.9, 2.1] },
  { name: 'bridge', eye: [4.6, -6.2, -2.6], target: [0, -2.6, -2.3] },
  { name: 'deform-part', eye: [6, -9.5, 3.6], target: [0, -8.6, 3] },
  { name: 'shell-part', eye: [1.7, 10.2, -2.4], target: [0, 7, -1.6] },
];

/** `d` with each part's faces all given the attributes most of its triangles have, so a change of paint can't be read as shading. */
function onePaintPerPart(d: Design): Design {
  const parts = d.parts.map((p) => {
    const faces = p.faces ?? [];
    const tally = new Map<string, { attr: Uint8Array; n: number }>();
    for (const f of faces) {
      const k = [...f.attr].join(',');
      const t = tally.get(k);
      if (t) t.n += f.tris.length;
      else tally.set(k, { attr: f.attr as Uint8Array, n: f.tris.length });
    }
    let best: { attr: Uint8Array; n: number } | undefined;
    for (const t of tally.values()) if (!best || t.n > best.n) best = t;
    return best ? { ...p, faces: faces.map((f) => ({ ...f, attr: best.attr })) } : p;
  });
  return { ...d, parts } as Design;
}

if (process.argv[1] && resolve(process.argv[1]).toLowerCase() === fileURLToPath(import.meta.url).toLowerCase()) {
  const d = buildShowcase();
  const out = resolve(import.meta.dirname, '../../../../../out/hull-showcase');
  mkdirSync(out, { recursive: true });
  writeFileSync(resolve(out, `${SHOWCASE_NAME}.SoH`), api.saveDesign(d));
  console.log(`wrote out/hull-showcase/${SHOWCASE_NAME}.SoH`);
  writeFileSync(resolve(out, 'sheet.png'), api.contactSheet(d, ['top', 'left', 'front', 'three-quarter'], { size: 768, labels: true }));
  console.log('wrote out/hull-showcase/sheet.png');
  // Close-ups: the edit view's three suns, lit per pixel from the stored normals, one paint to a part.
  const plain = onePaintPerPart(d);
  for (const c of CLOSEUPS) {
    writeFileSync(resolve(out, `${c.name}.png`), api.render(plain, { view: { eye: c.eye, target: c.target, up: [0, 0, 1] }, size: 768, labels: false, look: 'edit', perPixelLighting: true }));
    console.log(`wrote out/hull-showcase/${c.name}.png`);
  }
  let total = 0;
  for (const p of d.parts) {
    const n = (p.faces ?? []).reduce((k, f) => k + f.tris.length, 0);
    total += n;
    console.log(`part ${p.id}: ${(p.faces ?? []).length} faces, ${n} triangles`);
  }
  console.log(`${total} triangles, ${((100 * total) / api.MAX_SHAPE_TRIANGLES).toFixed(1)} % of the ${api.MAX_SHAPE_TRIANGLES} a design can hold`);
  const problems = [...new Set(api.checkDesign(d).problems.map((p) => p.id))];
  const baseline = new Set(api.checkDesign(hullOnlyBaseline()).problems.map((p) => p.id));
  console.log(`check: ${problems.length} kinds of problem, ${problems.filter((id) => !baseline.has(id)).length} that a hull-only design doesn't have`);
  const notes = api.shapeNotes(d).filter((n) => n.id !== 'triangle-budget');
  console.log(`shape notes: ${notes.length}`);
}
