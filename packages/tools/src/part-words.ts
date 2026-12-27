// SPDX-License-Identifier: MIT
// How an answer words a part, a place and a length, for what the tools say of parts against each other: one way for all of them. In Rust: point_text in build/hull/frames.rs.
import type { Vec3 } from '@drydock-soh/core/api';

const fixed = (x: number, digits: number): string => (Math.round(x * 10 ** digits) / 10 ** digits + 0).toFixed(digits);

/** "part 12 (Nacelle)"; "part 12" for a part with no display name. */
export function partText(names: Readonly<Record<string, string>>, id: number): string {
  const name = Object.hasOwn(names, String(id)) ? names[String(id)] : undefined;
  return name === undefined ? `part ${id}` : `part ${id} (${name})`;
}

/** "(40.0, 12.0, -6.0)", in feet. */
export const placeText = (p: Vec3): string => `(${p.map((x) => fixed(x, 1)).join(', ')})`;

/** "22.0 ft"; under 1 ft, where a hundredth matters, "0.35 ft". */
export const feetText = (ft: number): string => `${fixed(ft, Math.abs(ft) < 0.995 ? 2 : 1)} ft`;
