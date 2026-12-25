// SPDX-License-Identifier: MIT
// What a design's notes hold, counted for one short line: Claude is told so when notes were lost, came from an older place
// or were put back (tools' open_design, and the app's).

/** What of a companion is counted, whichever of its types the caller has. */
interface Counted {
  readonly names: object;
  readonly links: object;
  readonly doors: object;
  readonly stationSets: object;
  readonly probes: readonly unknown[];
  readonly references: readonly unknown[];
  readonly sketches: readonly unknown[];
  readonly groups?: object;
  readonly rooms?: { readonly rooms: object };
  readonly props?: { readonly placed: object };
  readonly library?: { readonly props: object };
  readonly surface?: { readonly stacks?: object };
}

const list = (all: readonly string[]): string => (all.length < 2 ? (all[0] ?? '') : `${all.slice(0, -1).join(', ')} and ${all[all.length - 1]}`);

/** "12 rooms, 3 named parts and 1 painted texture"; what there is none of is left out, and "only settings" is said of notes with none of these. */
export function notesHeld(c: Counted): string {
  const size = (o: object | undefined): number => (o === undefined ? 0 : Object.keys(o).length);
  const counts: readonly (readonly [number, string, string])[] = [
    [size(c.rooms?.rooms), 'room', 'rooms'],
    [size(c.names), 'named part', 'named parts'],
    [size(c.groups), 'group', 'groups'],
    [size(c.links), 'set of linked copies', 'sets of linked copies'],
    [size(c.props?.placed), 'placed prop', 'placed props'],
    [size(c.library?.props), 'library prop', 'library props'],
    [size(c.surface?.stacks), 'painted texture', 'painted textures'],
    [size(c.doors), 'door record', 'door records'],
    [size(c.stationSets), 'changed station set', 'changed station sets'],
    [c.probes.length, 'saved route', 'saved routes'],
    [c.references.length, 'reference picture', 'reference pictures'],
    [c.sketches.length, 'sketch', 'sketches'],
  ];
  return list(counts.filter(([n]) => n > 0).map(([n, one, more]) => `${n} ${n === 1 ? one : more}`)) || 'only settings';
}
