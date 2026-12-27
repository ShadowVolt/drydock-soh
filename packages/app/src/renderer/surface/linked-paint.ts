// SPDX-License-Identifier: MIT
// What the Surface tab puts on the faces of a linked part (Both Sides, a linked duplicate) goes to its copies too. The other tabs
// have this from api.handEdits; that one looks for the parts at the top of an edit's arguments, so it misses UV edits, which name
// corners, and it refuses a copy that was turned away from its mate's symmetry plane, which paint has nothing to do with.
//
// Copies have the same faces in the same order, so faces picked on several copies are one pick on one of them, and the core carries
// that one's faces to the others (api.withLinked), texture, UVs, finish and glow included.
import * as api from '@drydock-soh/core/api';

type Links = Pick<api.Companion, 'links'>;

/** The edits that change how faces look. Each has the faces, or the corners of them, as its first argument. */
const PAINTS: ReadonlySet<string> = new Set<api.EditOp>([
  'applyTexture', 'applyLook', 'setFinish', 'setCornerGlow', 'setEffectIntensity', 'setEffectUV', 'tieToSystem', 'mapToStrip', 'mapToBest', 'snapToStrip',
  'unwrap', 'packIslands', 'projectUV', 'transformUV', 'stitchUVs', 'weldUVs', 'alignUVs', 'snapUVsToTexel', 'flipUVs',
]);

type Target = readonly api.UvSelection[] | { readonly corners: readonly api.UvCornerRef[] };
const isCorners = (t: unknown): t is { readonly corners: readonly api.UvCornerRef[] } => Array.isArray((t as { corners?: unknown } | null | undefined)?.corners);

const groupsIn = (c: Links): api.LinkGroup[] => Object.values(c.links ?? {});

/** For each part of a linked group that `named` has, and its copies: the one first named, which the edits are made on. */
function leadsOf(groups: readonly api.LinkGroup[], named: Iterable<number>): Map<number, number> {
  const leads = new Map<number, number>();
  for (const part of named) if (!leads.has(part)) for (const p of groups.find((g) => g.parts.some((x) => x.id === part))?.parts ?? []) leads.set(p.id, part);
  return leads;
}

/** Whether one of two copies is the mirror image of the other. */
function mirrored(groups: readonly api.LinkGroup[], a: number, b: number): boolean {
  const turned = (id: number): boolean => {
    const [a0, a1, a2, , b0, b1, b2, , c0, c1, c2] = groups.flatMap((g) => g.parts).find((p) => p.id === id)!.matrix as readonly number[] as [number, number, number, number, number, number, number, number, number, number, number];
    return a0 * (b1 * c2 - b2 * c1) - a1 * (b0 * c2 - b2 * c0) + a2 * (b0 * c1 - b1 * c0) < 0;
  };
  return turned(a) !== turned(b);
}

/** `faces` with those of a copy put on its lead, one selection for each lead. */
function facesOn(leads: ReadonlyMap<number, number>, faces: readonly api.UvSelection[]): api.UvSelection[] {
  const out: api.UvSelection[] = [], at = new Map<number, number>();
  for (const f of faces) {
    const lead = leads.get(f.part), i = lead === undefined ? undefined : at.get(lead);
    if (lead === undefined) out.push(f);
    else if (i === undefined) at.set(lead, out.push({ ...f, part: lead }) - 1);
    else {
      const was = out[i]!, include = was.include === 'all' ? was.include : f.include ?? was.include;
      const listed = Array.isArray(was.faces) && Array.isArray(f.faces) ? [...new Set<number>([...was.faces, ...f.faces])].sort((x, y) => x - y) : 'all';
      out[i] = { ...was, faces: listed, ...(include === undefined ? {} : { include }) };
    }
  }
  return out;
}

/** The same for corners, each once. A mirror image has the three corners of each triangle in the opposite order. */
function cornersOn(groups: readonly api.LinkGroup[], leads: ReadonlyMap<number, number>, corners: readonly api.UvCornerRef[]): api.UvCornerRef[] {
  const out: api.UvCornerRef[] = [], seen = new Set<string>(), turned = new Map<number, boolean>();
  for (const c of corners) {
    const lead = leads.get(c.part);
    if (lead === undefined) {
      out.push(c);
      continue;
    }
    if (!turned.has(c.part)) turned.set(c.part, mirrored(groups, c.part, lead));
    const corner = turned.get(c.part) ? c.corner - (c.corner % 3) + 2 - (c.corner % 3) : c.corner;
    const key = `${lead} ${c.face} ${corner}`;
    if (!seen.has(key)) out.push({ ...c, part: lead, corner });
    seen.add(key);
  }
  return out;
}

/** `faces` as linkedEdits edits them: those picked on several copies all on the first copy named. For what is worked out on the faces before the edit is made. */
export function linkedFaces(c: Links, faces: readonly api.UvSelection[]): api.UvSelection[] {
  return facesOn(leadsOf(groupsIn(c), faces.map((f) => f.part)), faces);
}

/** The same for corners. */
export function linkedCorners(c: Links, corners: readonly api.UvCornerRef[]): api.UvCornerRef[] {
  const groups = groupsIn(c);
  return cornersOn(groups, leadsOf(groups, corners.map((x) => x.part)), corners);
}

/** `parts` and every copy linked to one of them: what a preview draws again. */
export function linkedParts(c: Links, parts: Iterable<number>): Set<number> {
  const out = new Set(parts);
  for (const g of groupsIn(c)) if (g.parts.some((p) => out.has(p.id))) for (const p of g.parts) out.add(p.id);
  return out;
}

/**
 * `edits` as one that changes every copy of the linked parts whose faces they paint; `edits` themselves where they paint none.
 * Every hand edit of the Surface tab that takes faces or corners goes through here, its previews too.
 */
export function linkedEdits(c: Links, edits: readonly api.Edit[]): readonly api.Edit[] {
  const groups = groupsIn(c);
  if (!groups.length) return edits;
  const targetOf = (e: api.Edit): Target | null => {
    const t = PAINTS.has(e.op) ? e.args[0] : null;
    return Array.isArray(t) || isCorners(t) ? (t as Target) : null;
  };
  const named = edits.flatMap((e) => {
    const t = targetOf(e);
    return t === null ? [] : (isCorners(t) ? t.corners : t).map((x) => x.part);
  });
  const leads = leadsOf(groups, named);
  if (!leads.size) return edits;
  const corners = <T extends { readonly corners: readonly api.UvCornerRef[] }>(t: T): T => ({ ...t, corners: cornersOn(groups, leads, t.corners) });
  // Copies show the same texels. A pack leaves an island in place while one that isn't picked lies on it, so all of the copies are picked: it moves them as
  // one. Separate would lay each by itself, only for the lead's place to be taken by all.
  const together = (faces: readonly api.UvSelection[], opts: unknown): api.UvSelection[] => {
    if ((opts as api.PackIslandsOptions | undefined)?.overlaps === 'separate') return [...faces];
    return faces.flatMap((f) => [f, ...(groups.find((g) => g.parts.some((p) => p.id === f.part))?.parts ?? []).filter((p) => p.id !== f.part).map((p) => ({ ...f, part: p.id }))]);
  };
  const onLead = (e: api.Edit): api.Edit => {
    const t = targetOf(e);
    if (t === null) return e;
    const [, second, ...rest] = e.args as readonly unknown[];
    // transformUV and unwrap name the corners they move among their options.
    const o = second as { target?: unknown; drag?: unknown } | undefined;
    const opts = isCorners(o?.target) ? { ...o, target: corners(o.target) } : isCorners(o?.drag) ? { ...o, drag: corners(o.drag) } : second;
    const args = [isCorners(t) ? corners(t) : e.op === 'packIslands' ? together(facesOn(leads, t), second) : facesOn(leads, t), ...(e.args.length > 1 ? [opts] : []), ...rest];
    return { ...e, args } as unknown as api.Edit;
  };
  // The core takes the faces of the first copy that changed. An edit that also moves textures in the palette changes them all, so the lead goes first.
  const touched = groups.flatMap((g) => {
    const lead = g.parts.find((p) => leads.get(p.id) === p.id);
    return lead ? [{ parts: [lead, ...g.parts.filter((p) => p !== lead)] }] : [];
  });
  return [api.withLinked(touched, edits.map(onLead))];
}
