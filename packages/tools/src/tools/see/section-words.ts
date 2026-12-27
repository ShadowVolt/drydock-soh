// SPDX-License-Identifier: MIT
// A section, a distance and volumes in words. The numbers are the core's (geometry/section/, checks/part_volume.rs).
import type { Apart, PartVolumes, ShipSection } from '@drydock-soh/core-rs';

type Names = Readonly<Record<string, string>>;

/**
 * What a section says, a line each: the parts it cuts with their sizes in the plane, then the relations: "part 12 (Nacelle) lies 1.0 ft deep in part 4, at (x, y, z)", "0.30 ft between part 4 and
 * part 7, at ...", "part 9 stands 0.5 ft above part 4". `colors`: each part's color in the picture, by the section's order; null without a picture. `numbers`: the outlines too, as [right, up] points
 * with what right and up are on the ship, at most 400 points in all and then how many more. A section that cuts nothing says so, and where the ship is.
 */
export function sectionText(section: ShipSection, names: Names, colors: readonly string[] | null, numbers: boolean): string {
  void [section, names, colors, numbers];
  throw new Error('not built yet: a section in words');
}

/** "At (x, y, z): 0.30 ft between part 12 and part 14; part 12 stands out by 0.5 ft." for each point. */
export function apartText(found: readonly Apart[], a: number, b: number, names: Names): string {
  void [found, a, b, names];
  throw new Error('not built yet: a distance in words');
}

/** Each part's volume, what every two share, and what is counted twice in all, in cubic meters. */
export function volumesText(v: PartVolumes, names: Names): string {
  void [v, names];
  throw new Error('not built yet: volumes in words');
}
