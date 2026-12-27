// SPDX-License-Identifier: MIT
// What the Surface tab puts on the faces of a linked part (Both Sides, a linked duplicate) goes to its copies too. The other tabs
// have this from api.handEdits; that one looks for the parts at the top of an edit's arguments, so it misses UV edits, which name
// corners, and it refuses a copy that was turned away from its mate's symmetry plane, which paint has nothing to do with.
//
// Copies have the same faces in the same order, so faces picked on several copies are one pick on one of them, and the core carries
// that one's faces to the others (api.withLinked), texture, UVs, finish and glow included. Pins and marked seams aren't on the faces, so
// they are put on every copy here: a corner pinned on one holds on all, whichever is picked.
import * as api from '@drydock-soh/core/api';
import { cornerRefs, pinnedCorners, uvViewOf } from './uv-pick';

type Links = Pick<api.Companion, 'links'>;
type On = { readonly design: api.Design; readonly companion: api.Companion };

/** The edits that change how faces look. Each has the faces, or the corners of them, as its first argument. */
const PAINTS: ReadonlySet<string> = new Set<api.EditOp>([
  'applyTexture', 'applyLook', 'setFinish', 'setCornerGlow', 'setEffectIntensity', 'setEffectUV', 'tieToSystem', 'mapToStrip', 'mapToBest', 'snapToStrip',
  'unwrap', 'packIslands', 'projectUV', 'transformUV', 'stitchUVs', 'weldUVs', 'alignUVs', 'snapUVsToTexel', 'flipUVs',
]);

/** Those of them that lay UVs and leave every face as it is, so that a corner has the same number after them. */
const LAYS: ReadonlySet<string> = new Set<api.EditOp>(['applyTexture', 'snapToStrip', 'unwrap', 'packIslands', 'projectUV', 'transformUV', 'stitchUVs', 'weldUVs', 'alignUVs', 'snapUVsToTexel', 'flipUVs']);
/** The edits that mark faces, corners or edges and change no face. */
const MARKS: ReadonlySet<string> = new Set<api.EditOp>(['pinUVs', 'markSeams', 'seamsFromAngle', 'clearPendingSeams']);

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

/** `faces` and the same faces of every copy. */
const facesOnAll = (groups: readonly api.LinkGroup[], faces: readonly api.UvSelection[]): api.UvSelection[] => faces.flatMap((f) => [f, ...matesOf(groups, f.part).map((part) => ({ ...f, part }))]);

/** The other copies of `part`. */
const matesOf = (groups: readonly api.LinkGroup[], part: number): number[] => (groups.find((g) => g.parts.some((p) => p.id === part))?.parts ?? []).map((p) => p.id).filter((id) => id !== part);

/** `corners` on their leads, on every other copy of those. */
const cornersOnMates = (groups: readonly api.LinkGroup[], corners: readonly api.UvCornerRef[]): api.UvCornerRef[] =>
  corners.flatMap((c) => matesOf(groups, c.part).flatMap((part) => cornersOn(groups, new Map([[c.part, part]]), [c])));

/** A pin or a seam put on, or taken off, every copy of the parts that `e` names. */
function markedOnAll(h: On, groups: readonly api.LinkGroup[], e: api.Edit): api.Edit[] {
  const [t, ...rest] = e.args as readonly [unknown, ...unknown[]];
  const on = (target: unknown): api.Edit => ({ ...e, args: [target, ...rest] }) as unknown as api.Edit;
  if (isCorners(t)) {
    const own = cornersOn(groups, leadsOf(groups, t.corners.map((c) => c.part)), t.corners);
    return [on({ ...t, corners: [...own, ...cornersOnMates(groups, own)] })];
  }
  if (Array.isArray(t)) {
    const faces = t as readonly api.UvSelection[];
    return [on(facesOnAll(groups, facesOn(leadsOf(groups, faces.map((f) => f.part)), faces)))];
  }
  // Edges of a part, by their ends: a copy's are found by the corners that lie there.
  const { part, edges } = t as { readonly part: number; readonly edges: readonly (readonly [api.Vec3, api.Vec3])[] };
  const mates = matesOf(groups, part);
  if (!mates.length) return [e];
  const { faces } = uvViewOf(h.design, [part, ...mates].map((id) => ({ part: id, include: 'all' })), 'base');
  const near = (p: api.Vec3, q: api.Vec3): boolean => p.every((x, k) => Math.abs(x - q[k]!) <= 1e-4);
  const cornerAt = (p: api.Vec3): api.UvCornerRef | null => {
    for (const f of faces) if (f.part === part) for (let corner = 0; corner < f.pos.length; corner++) if (near(f.pos[corner]!, p)) return { part, face: f.face, corner };
    return null;
  };
  const there = (p: api.Vec3, mate: number): api.Vec3 | null => {
    const c = cornerAt(p), m = c && cornersOn(groups, new Map([[part, mate]]), [c])[0]!;
    return (m && faces.find((f) => f.part === mate && f.face === m.face)?.pos[m.corner]) ?? null;
  };
  return [e, ...mates.flatMap((mate) => {
    const moved = edges.flatMap(([a, b]) => {
      const p = there(a, mate), q = there(b, mate);
      return p && q ? [[p, q] as const] : [];
    });
    return moved.length ? [on({ part: mate, edges: moved })] : [];
  })];
}
/** What goes round an edit of the leads for its pins and seams: a corner pinned on any copy is pinned on the lead first, and on every copy after it. */
function marksRound(h: On, groups: readonly api.LinkGroup[], touched: readonly api.LinkGroup[], leads: ReadonlyMap<number, number>, edits: readonly api.Edit[]): { before: api.Edit[]; after: api.Edit[] } {
  const before: api.Edit[] = [], after: api.Edit[] = [];
  // An unwrap uses up the seams of the faces it lays, so those of the copies go too.
  const used = edits.flatMap((e) => (e.op === 'unwrap' ? (e.args[0] as readonly api.UvSelection[]).flatMap((f) => matesOf(groups, f.part).map((part) => ({ ...f, part }))) : []));
  if (used.length) before.push(api.clearPendingSeams(used));
  const pins = h.companion.surface?.uvPins ?? [];
  if (!pins.length || !edits.some((e) => LAYS.has(e.op))) return { before, after };
  for (const layer of ['base', 'effect'] as const) {
    const parts = touched.flatMap((g) => g.parts).filter((p) => pins.some((x) => x.part === p.id && x.layer === layer));
    if (!parts.length) continue;
    const view = uvViewOf(h.design, parts.map((p) => ({ part: p.id, include: 'all' })), layer);
    const own = cornersOn(groups, leads, cornerRefs(view, pinnedCorners(view, pins)));
    if (!own.length) continue;
    const mates = cornersOnMates(groups, own);
    // The copies' UVs are about to be the lead's: they are pinned to those, not to what they were.
    before.push(api.pinUVs({ corners: own }, true, layer), api.pinUVs({ corners: mates }, false, layer));
    after.push(api.pinUVs({ corners: mates }, true, layer));
  }
  return { before, after };
}

/**
 * `edits` as one that changes every copy of the linked parts whose faces they paint; `edits` themselves where they paint none.
 * Every hand edit of the Surface tab that takes faces, corners or edges goes through here, its previews too.
 */
export function linkedEdits(h: On, edits: readonly api.Edit[]): readonly api.Edit[] {
  const groups = groupsIn(h.companion);
  if (!groups.length) return edits;
  if (edits.some((e) => MARKS.has(e.op))) return edits.flatMap((e) => (MARKS.has(e.op) ? markedOnAll(h, groups, e) : [e]));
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
    return facesOnAll(groups, faces);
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
  const onLeads = edits.map(onLead);
  const { before, after } = marksRound(h, groups, touched, leads, onLeads);
  return [...before, api.withLinked(touched, onLeads), ...after];
}
