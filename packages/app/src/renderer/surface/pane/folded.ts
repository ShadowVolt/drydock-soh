// SPDX-License-Identifier: MIT
// Lines of faces put back onto the one picture that the pane shows while one looks. The faces run on past its sides, as far
// as the texture repeats: each line is cut where it leaves the picture, and each piece of it is drawn where that part of the
// picture is. Pure numbers.

/** The most pieces a line is cut into: past that the picture is full of them. */
const MOST = 40;
/** A crossing nearer the line's end than this share of it is that end. */
const END = 1e-4;

/** Where, along a line from `a` to `b`, it crosses a whole number: shares of its length, the ends left out. */
function crossings(a: number, b: number): number[] {
  const out: number[] = [];
  const lo = Math.min(a, b);
  const hi = Math.max(a, b);
  for (let n = Math.ceil(lo); n <= hi && out.length < MOST; n++) {
    const t = (n - a) / (b - a);
    if (t > END && t < 1 - END) out.push(t);
  }
  return out;
}

/** The whole picture that `v` lies on, by its number. A line along a side of it is that picture's own side: the top one's stays at the top. */
function sheetOf(v: number): number {
  const near = Math.round(v);
  if (Math.abs(v - near) < END) return near >= 1 ? near - 1 : near;
  return Math.floor(v);
}

const unit = (v: number): number => Math.max(0, Math.min(1, v));

/** `lines`, UV ends with 4 numbers a line, folded onto the picture (UV 0 to 1 both ways). */
export function folded(lines: ArrayLike<number>): Float32Array {
  const out: number[] = [];
  for (let o = 0; o + 3 < lines.length; o += 4) {
    const [u0, v0, u1, v1] = [lines[o]!, lines[o + 1]!, lines[o + 2]!, lines[o + 3]!];
    if (!Number.isFinite(u0 + v0 + u1 + v1)) continue;
    const at = [0, ...[...crossings(u0, u1), ...crossings(v0, v1)].sort((a, b) => a - b), 1];
    for (let k = 0; k + 1 < at.length; k++) {
      const a = at[k]!;
      const b = at[k + 1]!;
      if (b - a < END) continue;
      const m = (a + b) / 2;
      const left = sheetOf(u0 + (u1 - u0) * m);
      const low = sheetOf(v0 + (v1 - v0) * m);
      out.push(unit(u0 + (u1 - u0) * a - left), unit(v0 + (v1 - v0) * a - low), unit(u0 + (u1 - u0) * b - left), unit(v0 + (v1 - v0) * b - low));
    }
  }
  return Float32Array.from(out);
}
