// SPDX-License-Identifier: MIT
// A hallway's cross-sections as the form pane has them, and back. Laid straight, a hallway is a form along y: across is to the right, looking the way on, up is over its floor, and
// a section stands as many feet along as it does on the way. In the hallway's record all of it is in shares: of its width, its height and its length (companion RunShape).
import type * as api from '@drydock-soh/core/api';
import { newShape, startOptions, type FormStart } from '../../model/form/form-shape';

const HERE: api.Mat4 = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
/** Nearer than this to a share is that share. */
const SAME = 1e-6;
/** The least a hallway is wide and high. */
const LEAST_FT = 1;

const free = (taken: readonly { readonly id: string }[]): string => {
  for (let i = 1; ; i++) if (!taken.some((s) => s.id === `s${i}`)) return `s${i}`;
};

/** The form that a hallway `long` feet long is, with a section at each of its ends. */
export function formOfRun(run: api.Run, long: number): api.FormShape {
  if (!run.shape) return sized(newShape('block', 'y', [0, 0, 0]), run, long);
  const { corners, half, smooth } = run.shape;
  const all = run.shape.sections.map((s): api.FormSection => ({
    id: s.id, at: s.at * long, places: s.places.map((p): api.Vec3 => [p[0] * run.width, s.at * long, p[1] * run.height]), radii: s.radii.map((r) => r * run.height),
  }));
  const [first, last] = [all[0]!, all.at(-1)!];
  if (first.at > SAME * long) all.unshift(moved({ ...first, id: free(all) }, 0));
  // Round the seam a ring goes on to its first section.
  if (last.at < (1 - SAME) * long) all.push(moved({ ...(run.closed ? all[0]! : last), id: free(all) }, long));
  return { axis: 'y', frame: HERE, corners, half, smooth, sections: all, ends: 'both' };
}
const moved = (s: api.FormSection, at: number): api.FormSection => ({ ...s, at, places: s.places.map((p): api.Vec3 => [p[0], at, p[2]]) });

/** One of the pane's starts, as large as the hallway is. */
export const startOf = (start: FormStart, run: api.Run, long: number): api.FormShape => sized(newShape(start, 'y', [0, 0, 0], startOptions(start)), run, long);
function sized(f: api.FormShape, run: api.Run, long: number): api.FormShape {
  const all = f.sections.flatMap((s) => s.places);
  const [w, h] = [2 * Math.max(...all.map((p) => p[0])), Math.max(...all.map((p) => p[2]))];
  const [x, z] = [run.width / w, run.height / h];
  const sections = f.sections.map((s, i): api.FormSection => {
    const at = i === 0 ? 0 : long;
    return { ...s, at, places: s.places.map((p): api.Vec3 => [p[0] * x, at, p[2] * z]), radii: s.radii.map((r) => r * Math.min(x, z)) };
  });
  return { ...f, frame: HERE, sections, ends: 'both' };
}

/** `f` with its first and last sections at the hallway's ends, where they belong, and a ring's last as its first. */
export function endsKept(f: api.FormShape, long: number, closed: boolean, first: boolean): api.FormShape {
  const n = f.sections.length - 1;
  const sections = f.sections.map((s, i) => (i === 0 ? moved(s, 0) : i === n ? moved(s, long) : s.at < 0 || s.at > long ? moved(s, Math.min(long, Math.max(0, s.at))) : flat(s)));
  if (closed) {
    const [a, b] = [sections[0]!, sections[n]!];
    if (first) sections[n] = { ...moved(a, long), id: b.id };
    else sections[0] = { ...moved(b, 0), id: a.id };
  }
  return { ...f, sections };
}
/** A hallway's section stands square to its way. */
const flat = (s: api.FormSection): api.FormSection => (s.places.every((p) => p[1] === s.at) ? s : moved(s, s.at));

/** The hallway with the sections of `f`. A box all along is a hallway without any. */
export function runOfForm(run: api.Run, f: api.FormShape, long: number): api.Run {
  const all = f.sections.flatMap((s) => s.places);
  const width = Math.max(LEAST_FT, 2 * Math.max(...all.map((p) => Math.abs(p[0]))));
  const height = Math.max(LEAST_FT, ...all.map((p) => p[2]));
  const { shape: _, ...box } = run;
  if (isBox(f, width, height)) return { ...box, width, height };
  const shares = f.sections.map((s): api.RunSection => ({
    id: s.id, at: Math.min(1, Math.max(0, s.at / long)), places: s.places.map((p): api.Vec2 => [p[0] / width, p[2] / height]), radii: s.radii.map((r) => r / height),
  }));
  // A ring's last section is its first again.
  const sections = run.closed && shares.length > 1 ? shares.slice(0, -1) : shares;
  return { ...box, width, height, shape: { corners: f.corners, half: f.half, smooth: f.smooth, sections } };
}
function isBox(f: api.FormShape, width: number, height: number): boolean {
  if (!f.half || f.corners.length !== 2 || f.sections.length !== 2) return false;
  const near = (a: number, b: number): boolean => Math.abs(a - b) < 1e-6;
  return f.sections.every((s) => s.radii.every((r) => r === 0) && s.places.every((p, i) => near(p[0], width / 2) && near(p[2], i === 0 ? 0 : height)));
}
