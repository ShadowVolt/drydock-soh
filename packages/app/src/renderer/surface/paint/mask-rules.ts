// SPDX-License-Identifier: MIT
// What the mask form holds while the user is choosing (mask-form.ts), and how it becomes a layer's mask: core's rules
// (LayerMask with `rules`), each length in feet, whatever unit is shown. No page here, so a test can ask it.
import type * as api from '@drydock-soh/core/api';

export type MaskKind = api.MaskRule['kind'];
export type Toward = 'up' | 'down' | 'fore' | 'aft' | 'port' | 'starboard' | 'other';

/** One rule as the form has it: a field for each kind, so that going from one kind to another and back loses nothing. */
export interface RuleDraft {
  kind: MaskKind;
  how: api.MaskHow;
  /** Near an edge: reach and fade in feet, and the least angle. */
  reach: number;
  soft: number;
  sharper: number;
  /** Heights in feet; null for no end. */
  from: number | null;
  to: number | null;
  over: 'ship' | 'floor';
  heightSoft: number;
  toward: Toward;
  /** The direction when it is none of those with a name. */
  way: readonly [number, number, number];
  within: number;
  facingSoft: number;
}

export interface MaskDraft {
  rules: RuleDraft[];
  /** The faces of the rule by faces, by their corners. */
  faces: readonly api.FaceMark[];
  /** Noise that eats into the borders, whether it is on or not. */
  rough: boolean;
  size: number;
  amount: number;
  seed: number;
}

/** The bow lies toward +y and starboard toward +x. */
export const WAYS: Readonly<Record<Exclude<Toward, 'up' | 'down' | 'other'>, readonly [number, number, number]>> = { fore: [0, 1, 0], aft: [0, -1, 0], port: [-1, 0, 0], starboard: [1, 0, 0] };

/** The most rules a mask has, as core has it. */
export const MOST_RULES = 16;

/** A new rule of `kind`. */
export function newRule(kind: MaskKind, how: api.MaskHow = 'both'): RuleDraft {
  return { kind, how, reach: 0.25, soft: 0.25, sharper: 30, from: null, to: 1, over: 'ship', heightSoft: 0.5, toward: 'up', way: [0, 0, 1], within: 60, facingSoft: 20 };
}

/** The first draft of a mask for a layer that has none: wear along the outer edges, a little rough. */
export const newDraft = (): MaskDraft => ({ rules: [newRule('outer-edge')], faces: [], rough: true, size: 0.5, amount: 0.5, seed: 1 });

export const towardOf = (w: 'up' | 'down' | readonly number[]): Toward => {
  if (typeof w === 'string') return w;
  return (Object.keys(WAYS) as (keyof typeof WAYS)[]).find((k) => WAYS[k].every((x, i) => x === w[i])) ?? 'other';
};

/** The draft that says what `mask` does; a new one for no mask, or a painted one. */
export function draftOf(mask: api.LayerMask | null | undefined): MaskDraft {
  if (!mask || 'file' in mask) return newDraft();
  const bare = { ...newDraft(), rough: false };
  if (!mask.rules) return { ...bare, rules: [newRule('faces')], faces: mask.faces };
  const rules = mask.rules.map((r): RuleDraft => {
    const d = newRule(r.kind, r.how);
    switch (r.kind) {
      case 'outer-edge':
      case 'inner-corner':
        return { ...d, reach: r.within, soft: r.fade ?? r.within, sharper: r.sharper ?? d.sharper };
      case 'height':
        return { ...d, from: r.from ?? null, to: r.to ?? null, over: r.over ?? 'ship', heightSoft: r.fade ?? d.heightSoft };
      case 'facing':
        return { ...d, toward: towardOf(r.toward), way: typeof r.toward === 'string' ? d.way : r.toward, within: r.within ?? d.within, facingSoft: r.fade ?? Math.min(d.facingSoft, r.within ?? d.within) };
      case 'faces':
        return d;
    }
  });
  const n = mask.noise;
  return { rules, faces: mask.faces ?? [], rough: !!n, size: n?.size ?? bare.size, amount: n?.amount ?? bare.amount, seed: n?.seed ?? 1 };
}

/** The mask draft `d` stands for, as core takes it. */
export function maskOf(d: MaskDraft): api.LayerMask {
  // A set of faces alone is the mask it always was, which any version of Drydock reads.
  if (d.rules.length === 1 && d.rules[0]!.kind === 'faces' && d.rules[0]!.how !== 'not' && !d.rough) return { faces: d.faces };
  const rules = d.rules.map((r): api.MaskRule => {
    const { kind, how } = r;
    switch (kind) {
      case 'outer-edge':
      case 'inner-corner':
        return { kind, how, within: r.reach, fade: Math.min(r.soft, r.reach), sharper: r.sharper };
      case 'height':
        return { kind, how, ...(r.from === null ? {} : { from: r.from }), ...(r.to === null ? {} : { to: r.to }), over: r.over, fade: r.heightSoft };
      case 'facing':
        return { kind, how, toward: r.toward === 'up' || r.toward === 'down' ? r.toward : r.toward === 'other' ? [...r.way] : [...WAYS[r.toward]], within: r.within, fade: Math.min(r.facingSoft, r.within) };
      case 'faces':
        return { kind, how };
    }
  });
  return { rules, ...(d.rough ? { noise: { size: d.size, amount: d.amount, seed: d.seed } } : {}), ...(d.rules.some((r) => r.kind === 'faces') ? { faces: d.faces } : {}) };
}

export type DraftFault = 'noRule' | 'noFaces' | 'noHeight' | 'upsideDown';

/** What keeps draft `d` from being a mask, or null when nothing does. Each number's own limits are its field's. */
export function draftFault(d: MaskDraft): DraftFault | null {
  if (!d.rules.length) return 'noRule';
  for (const r of d.rules) {
    if (r.kind === 'faces' && !d.faces.length) return 'noFaces';
    if (r.kind === 'height' && r.from === null && r.to === null) return 'noHeight';
    if (r.kind === 'height' && r.from !== null && r.to !== null && r.from >= r.to) return 'upsideDown';
  }
  return null;
}
