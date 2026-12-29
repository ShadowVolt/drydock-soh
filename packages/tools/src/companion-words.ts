// SPDX-License-Identifier: MIT
// What a change to each part of the companion is called, for the answers and the hand-edit note: one wording, in the
// companion's own key order (core's COMPANION_KEYS: stationSets, probes, references, symmetry, links, sketches, names, hiddenFaces, doors, library, props, surface, systems, newPartType, rooms, groups, folding, drawings, guide, ignored).

/** What a companion change changed, in words, by companion key. */
export const COMPANION_WORDS = Object.freeze({
  stationSets: 'the station sets changed', probes: 'the saved routes changed',
  references: 'the reference pictures changed', symmetry: 'the live symmetry changed', links: 'the linked copies changed', sketches: 'the sketches changed',
  names: 'the part names changed', hiddenFaces: 'the hidden faces changed', doors: 'the door records changed',
  library: 'the props changed', props: 'the placed props changed', surface: 'the texture list changed', systems: 'the chosen quality changed', newPartType: 'the remembered type for new shapes changed',
  rooms: 'the rooms changed', groups: 'the groups changed', folding: 'how the landing gear folds changed', drawings: 'what parts are drawn with changed',
  guide: "the guide's ticked steps changed",
  ignored: 'the ignored checks changed',
  firingPoints: 'the firing points changed',
  systemMarkers: 'the system markers changed',
  modPacks: 'the linked mod packs changed',
} as const);
