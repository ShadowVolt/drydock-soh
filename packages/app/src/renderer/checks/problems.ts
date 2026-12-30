// SPDX-License-Identifier: MIT
// What is wrong with the open design, followed for as long as the page lives, and where the user is in it: the cause that is open,
// the place looked at, its marker. The Launch tab draws it (problems-panel.ts), F8 walks through it on every tab. It lists no
// problem by itself: core finds them, the document worker adds the interior's, and problem-list.ts has the rules.
import * as api from '@drydock-soh/core/api';
import type { InteriorProblem } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import type { ChecksState, DocumentHost } from '../document';
import { onPageStart } from '../frame/page-parts';
import { Follower } from '../interior/follow';
import { reportRefusal, type WorkspaceContext } from '../workspaces';
import { followInterior, ignoredChanged, onShownChecks, shownCauses, shownChecks } from './interior-checks';
import { asksInterior, causeRemedies, interiorByKey, mend, type CauseRemedy } from './mends';
import { causeRows, jumpTarget, nextIn, placeMark, placeNow, type CauseRow, type CauseView, type IgnoredRow } from './problem-list';
import { causeWords, placeParts } from './problem-text';
import { matchCustomModId, ModFeatureRegistry } from '../mods/feature-registry';
import { MAX_MOD_GROUP_BYTES, parseGroupTags, utf8ByteLength } from '../mods/tag-codec';
import { partRows } from '../view/part-rows';

/** Threshold at which a part's UTF-8 group string warns that it is approaching the 127-byte limit. */
export const MOD_GROUP_WARN_BYTES = 105;

export type ModProblemSeverity = 'error' | 'warning' | 'info';

export type ModProblemKind =
  | 'display-unpainted'
  | 'display-no-glow'
  | 'display-non-planar'
  | 'display-tilted-hologram'
  | 'missing-pack'
  | 'missing-rig'
  | 'missing-display'
  | 'missing-mod'
  | 'unsigned-mod'
  | 'group-bytes-near-limit'
  | 'group-bytes-exceeded';

export type ModQuickFixKind = 'paint-and-glow' | 'enable-glow';

export interface ModDiagnostic {
  readonly key: string;
  readonly kind: ModProblemKind;
  readonly severity: ModProblemSeverity;
  readonly title: string;
  readonly detail: string;
  readonly partIds: readonly number[];
  readonly modId?: string;
  readonly quickFix?: ModQuickFixKind;
}

export interface ModDiagnosticInspectors {
  readonly listParts?: (d: api.Design) => readonly { readonly id: number; readonly typeName: string; readonly group: string }[];
  readonly facesOf?: (d: api.Design, id: number) => readonly api.Face[];
  readonly faceAttributes?: (face: api.Face) => api.FaceAttributes;
  readonly cornerGlow?: (extra: Uint8Array) => readonly [number, number, number];
  readonly knownModIds?: readonly string[];
}

const FLAT_TOL_FT = 0.01;
const LEVEL_COS_TOL = Math.cos((2.0 * Math.PI) / 180.0);
const UNSIGNED_MP_NOTE = 'Multiplayer requires signed packs or an RFC1918 local server.';

type Vec3Num = readonly [number, number, number];

function vSub(a: Vec3Num, b: Vec3Num): Vec3Num {
  return [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
}

function vCross(a: Vec3Num, b: Vec3Num): Vec3Num {
  return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
}

function vDot(a: Vec3Num, b: Vec3Num): number {
  return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}

function vLen(a: Vec3Num): number {
  return Math.hypot(a[0], a[1], a[2]);
}

function faceHasGlow(
  face: api.Face,
  attrs: api.FaceAttributes,
  cornerGlowFn: (extra: Uint8Array) => readonly [number, number, number],
): boolean {
  if ((attrs.selfIllumination ?? 0) > 0) return true;
  for (const tri of face.tris) {
    for (const v of tri) {
      if (!v.extra || v.extra.byteLength === 0) continue;
      const rgb = cornerGlowFn(v.extra);
      if (rgb[0] > 0 || rgb[1] > 0 || rgb[2] > 0) return true;
    }
  }
  return false;
}

function faceHasPaint(attrs: api.FaceAttributes): boolean {
  if (attrs.paint && attrs.paint.a > 0) return true;
  if (attrs.texIndex !== undefined && attrs.texIndex >= 0) return true;
  if (attrs.colorTheme !== undefined && attrs.colorTheme >= 0) return true;
  return false;
}

interface DisplayFaceCheck {
  readonly unpainted: boolean;
  readonly noGlow: boolean;
  readonly nonPlanar: boolean;
  readonly tiltedHologram: boolean;
}

function checkDisplayPartFaces(
  faces: readonly api.Face[],
  requireLevel: boolean,
  getAttrs: (f: api.Face) => api.FaceAttributes,
  getGlow: (extra: Uint8Array) => readonly [number, number, number],
): DisplayFaceCheck {
  let visibleTris: { pts: [Vec3Num, Vec3Num, Vec3Num]; front: Vec3Num }[] = [];
  let anyPaint = false;
  let anyGlow = false;

  for (const face of faces) {
    let attrs: api.FaceAttributes;
    try {
      attrs = getAttrs(face);
    } catch {
      attrs = {};
    }
    if (attrs.opacity !== undefined && !(attrs.opacity > 0)) continue;
    if (faceHasPaint(attrs)) anyPaint = true;
    if (faceHasGlow(face, attrs, getGlow)) anyGlow = true;
    for (const tri of face.tris) {
      if (tri.length < 3) continue;
      const p0 = tri[0]!.pos;
      const p1 = tri[1]!.pos;
      const p2 = tri[2]!.pos;
      const front = vCross(vSub(p2, p0), vSub(p1, p0));
      const len = vLen(front);
      if (len > 0 && Number.isFinite(len)) {
        visibleTris.push({ pts: [p0, p1, p2], front });
      }
    }
  }

  if (visibleTris.length === 0) {
    return { unpainted: true, noGlow: false, nonPlanar: false, tiltedHologram: false };
  }

  const unpainted = !anyPaint;
  const noGlow = !anyGlow;

  let twice = 0;
  let sx = 0;
  let sy = 0;
  let sz = 0;
  for (const t of visibleTris) {
    twice += vLen(t.front);
    sx += t.front[0];
    sy += t.front[1];
    sz += t.front[2];
  }
  const sumLen = Math.hypot(sx, sy, sz);
  let nonPlanar = false;
  let tiltedHologram = false;

  if (twice > 0) {
    if (sumLen < twice / 2) {
      nonPlanar = true;
    } else {
      const normal: Vec3Num = [sx / sumLen, sy / sumLen, sz / sumLen];
      const origin = visibleTris[0]!.pts[0];
      let lo = Infinity;
      let hi = -Infinity;
      for (const t of visibleTris) {
        if (vDot(t.front, normal) < 0) nonPlanar = true;
        for (const pt of t.pts) {
          const d = vDot(vSub(pt, origin), normal);
          if (d < lo) lo = d;
          if (d > hi) hi = d;
        }
      }
      if ((hi - lo) / 2 > FLAT_TOL_FT) nonPlanar = true;
      if (requireLevel && normal[2] < LEVEL_COS_TOL) tiltedHologram = true;
    }
  }

  return { unpainted, noGlow, nonPlanar, tiltedHologram };
}

/**
 * Collects Launch-tab `Mods` diagnostics across every part in `design`:
 * - invalid mod display faces (unpainted, no-glow, non-planar, tilted hologram)
 * - missing mods or asset packs referenced by part group tags
 * - unsigned mods/packs used by the ship (informational warning)
 * - group strings approaching (`>= 105`) or exceeding (`> 127`) the UTF-8 byte limit
 */
export function collectModDiagnostics(
  design: api.Design,
  companion: api.Companion,
  registry: ModFeatureRegistry,
  inspectors: ModDiagnosticInspectors = {},
): ModDiagnostic[] {
  const listParts = inspectors.listParts ?? partRows;
  const getFaces = inspectors.facesOf ?? ((d: api.Design, id: number) => api.facesOf(d, id));
  const getAttrs = inspectors.faceAttributes ?? ((f: api.Face) => api.faceAttributes(f));
  const getGlow = inspectors.cornerGlow ?? ((e: Uint8Array) => api.cornerGlow(e));

  const catalog = registry.getCatalog();
  const displayKinds = registry.getDisplayKinds();
  const modelRigs = registry.getModelRigs();

  const knownModIds = new Map<string, { name: string; signed: boolean; source: string }>();
  for (const m of catalog.mods) knownModIds.set(m.id, { name: m.name, signed: m.signed, source: m.source });
  const knownDisplayPacks = new Map<string, { name: string; signed: boolean; source: string }>();
  for (const p of catalog.displayPacks) knownDisplayPacks.set(p.id, { name: p.name, signed: p.signed, source: p.source });
  const knownModelPacks = new Map<string, { name: string; signed: boolean; source: string }>();
  for (const p of catalog.modelPacks) knownModelPacks.set(p.id, { name: p.name, signed: p.signed, source: p.source });
  const knownVoicePacks = new Map<string, { name: string; signed: boolean; source: string }>();
  for (const p of catalog.voicePacks) knownVoicePacks.set(p.id, { name: p.name, signed: p.signed, source: p.source });
  const knownKlaxonPacks = new Map<string, { name: string; signed: boolean; source: string }>();
  for (const p of catalog.klaxonPacks) knownKlaxonPacks.set(p.id, { name: p.name, signed: p.signed, source: p.source });
  const knownNpcPacks = new Map<string, { name: string; signed: boolean; source: string }>();
  for (const p of catalog.npcPacks ?? []) knownNpcPacks.set(p.id, { name: p.name, signed: p.signed, source: p.source });
  const allKnownModIds = new Set<string>([
    ...knownModIds.keys(),
    ...knownDisplayPacks.keys(),
    ...knownModelPacks.keys(),
    ...knownVoicePacks.keys(),
    ...knownKlaxonPacks.keys(),
    ...knownNpcPacks.keys(),
    ...registry.getInstalledModIds(),
    ...(inspectors.knownModIds ?? []),
    ...(companion.modPacks ?? []).map((r) => r.id),
  ]);

  const diagnostics: ModDiagnostic[] = [];
  const unsignedRefs = new Map<string, { name: string; partIds: number[]; isDev: boolean }>();
  const recordUnsigned = (id: string, name: string, source: string, partId: number): void => {
    let entry = unsignedRefs.get(id);
    if (!entry) {
      entry = { name, partIds: [], isDev: source === 'dev' };
      unsignedRefs.set(id, entry);
    }
    if (partId >= 0 && !entry.partIds.includes(partId)) entry.partIds.push(partId);
  };

  let rows: readonly { readonly id: number; readonly typeName: string; readonly group: string }[];
  try {
    rows = listParts(design);
  } catch {
    return diagnostics;
  }

  for (const part of rows) {
    const group = part.group ?? '';
    if (!group) continue;
    const partLabel = `${part.typeName} #${part.id}`;
    const bytes = utf8ByteLength(group);

    if (bytes > MAX_MOD_GROUP_BYTES) {
      diagnostics.push({
        key: `mod:group-exceeded:${part.id}`,
        kind: 'group-bytes-exceeded',
        severity: 'error',
        title: `${partLabel}: group string exceeds ${MAX_MOD_GROUP_BYTES}-byte limit`,
        detail: `${bytes} / ${MAX_MOD_GROUP_BYTES} UTF-8 bytes. Shorten the room name or remove a mod tag so the game can read every tag.`,
        partIds: [part.id],
      });
    } else if (bytes >= MOD_GROUP_WARN_BYTES) {
      diagnostics.push({
        key: `mod:group-near:${part.id}`,
        kind: 'group-bytes-near-limit',
        severity: 'warning',
        title: `${partLabel}: group string approaching ${MAX_MOD_GROUP_BYTES}-byte limit`,
        detail: `${bytes} / ${MAX_MOD_GROUP_BYTES} UTF-8 bytes. Adding more tags or longer names may exceed the limit.`,
        partIds: [part.id],
      });
    }

    const parsed = parseGroupTags(group, registry);

    // 1. Display tag reference + face validation.
    if (parsed.display) {
      const disp = parsed.display;
      const match = disp.pack
        ? displayKinds.find((d) => d.packId === disp.pack && d.kind === disp.kind)
        : displayKinds.find((d) => d.packId === null && d.kind === disp.kind);
      const isHologram = match ? match.hologram : disp.kind.includes('holo');

      if (disp.pack) {
        const packInfo = knownDisplayPacks.get(disp.pack);
        if (!packInfo) {
          diagnostics.push({
            key: `mod:missing-display-pack:${part.id}:${disp.pack}`,
            kind: 'missing-pack',
            severity: 'error',
            title: `${partLabel}: missing display pack "${disp.pack}"`,
            detail: `Tag ${disp.raw} references display pack "${disp.pack}", which is not installed or enabled.`,
            partIds: [part.id],
            modId: disp.pack,
          });
        } else {
          if (!match) {
            diagnostics.push({
              key: `mod:missing-display:${part.id}:${disp.pack}:${disp.kind}`,
              kind: 'missing-display',
              severity: 'error',
              title: `${partLabel}: missing display kind "${disp.kind}" in "${disp.pack}"`,
              detail: `Display pack "${disp.pack}" is installed, but does not define kind "${disp.kind}".`,
              partIds: [part.id],
              modId: disp.pack,
            });
          }
          if (!packInfo.signed) recordUnsigned(disp.pack, packInfo.name, packInfo.source, part.id);
        }
      } else {
        if (!match) {
          diagnostics.push({
            key: `mod:missing-display:${part.id}:${disp.kind}`,
            kind: 'missing-display',
            severity: 'error',
            title: `${partLabel}: missing mod display "${disp.kind}"`,
            detail: `Tag ${disp.raw} references display kind "${disp.kind}", but no enabled mod provides it.`,
            partIds: [part.id],
          });
        } else if (!match.signed) {
          recordUnsigned(match.modId, match.modName, match.source, part.id);
        }
      }

      // Face eligibility check.
      if (part.typeName === 'Mesh') {
        let faces: readonly api.Face[] = [];
        try {
          faces = getFaces(design, part.id);
        } catch {
          faces = [];
        }
        const check = checkDisplayPartFaces(faces, isHologram || disp.up, getAttrs, getGlow);
        if (check.unpainted) {
          diagnostics.push({
            key: `mod:display-unpainted:${part.id}`,
            kind: 'display-unpainted',
            severity: 'error',
            title: `${partLabel}: mod display face is unpainted`,
            detail: `Tag ${disp.raw} requires at least one visible painted face.`,
            partIds: [part.id],
            quickFix: 'paint-and-glow',
          });
        } else if (check.noGlow) {
          diagnostics.push({
            key: `mod:display-no-glow:${part.id}`,
            kind: 'display-no-glow',
            severity: 'warning',
            title: `${partLabel}: mod display face has no glow`,
            detail: `Tag ${disp.raw} will appear dark or unlit in the game without self-illumination or corner glow.`,
            partIds: [part.id],
            quickFix: 'enable-glow',
          });
        }
        if (check.nonPlanar) {
          diagnostics.push({
            key: `mod:display-non-planar:${part.id}`,
            kind: 'display-non-planar',
            severity: 'error',
            title: `${partLabel}: mod display face is not planar`,
            detail: `Tag ${disp.raw} requires a single flat face (within 0.01 ft). Flatten the face or extract a single quad.`,
            partIds: [part.id],
          });
        }
        if (check.tiltedHologram) {
          diagnostics.push({
            key: `mod:display-tilted:${part.id}`,
            kind: 'display-tilted-hologram',
            severity: 'error',
            title: `${partLabel}: hologram display face is tilted`,
            detail: `Tag ${disp.raw} requires a level face facing straight up (+Z within 2°).`,
            partIds: [part.id],
          });
        }
      }
    }

    // 2. Model rig pack reference (`#osm1-model-<pack>-<rig>`).
    if (parsed.model) {
      const mdl = parsed.model;
      const packInfo = knownModelPacks.get(mdl.pack);
      if (!packInfo) {
        diagnostics.push({
          key: `mod:missing-model-pack:${part.id}:${mdl.pack}`,
          kind: 'missing-pack',
          severity: 'error',
          title: `${partLabel}: missing model pack "${mdl.pack}"`,
          detail: `Tag ${mdl.raw} references model pack "${mdl.pack}", which is not installed or enabled.`,
          partIds: [part.id],
          modId: mdl.pack,
        });
      } else {
        const rigFound = modelRigs.some((r) => r.packId === mdl.pack && r.rigId === mdl.rigId);
        if (!rigFound) {
          diagnostics.push({
            key: `mod:missing-rig:${part.id}:${mdl.pack}:${mdl.rigId}`,
            kind: 'missing-rig',
            severity: 'error',
            title: `${partLabel}: missing rig "${mdl.rigId}" in "${mdl.pack}"`,
            detail: `Model pack "${mdl.pack}" is installed, but does not contain rig "${mdl.rigId}".`,
            partIds: [part.id],
            modId: mdl.pack,
          });
        }
        if (!packInfo.signed) recordUnsigned(mdl.pack, packInfo.name, packInfo.source, part.id);
      }
    }

    // 3. Anim / light tags attributed to part-fx when installed.
    if (parsed.anim || parsed.light) {
      const fx = knownModIds.get('part-fx');
      if (fx && !fx.signed) recordUnsigned('part-fx', fx.name, fx.source, part.id);
    }

    // 4. Custom `#osm1-x-<id>-*` tags (excluding `#osm1-x-sys-*` system markers).
    for (const custom of parsed.custom) {
      const info = knownModIds.get(custom.modId);
      if (!info) {
        diagnostics.push({
          key: `mod:missing-mod:${part.id}:${custom.modId}`,
          kind: 'missing-mod',
          severity: 'error',
          title: `${partLabel}: missing mod "${custom.modId}"`,
          detail: `Tag ${custom.raw} belongs to mod "${custom.modId}", which is not installed or enabled.`,
          partIds: [part.id],
          modId: custom.modId,
        });
      } else if (!info.signed) {
        recordUnsigned(custom.modId, info.name, info.source, part.id);
      }
    }

    for (const unk of parsed.unknownTags) {
      const customModId = matchCustomModId(unk, allKnownModIds);
      if (customModId) {
        const info = knownModIds.get(customModId);
        if (!info) {
          diagnostics.push({
            key: `mod:missing-mod:${part.id}:${customModId}`,
            kind: 'missing-mod',
            severity: 'error',
            title: `${partLabel}: missing mod "${customModId}"`,
            detail: `Tag ${unk} belongs to mod "${customModId}", which is not installed or enabled.`,
            partIds: [part.id],
            modId: customModId,
          });
        } else if (!info.signed) {
          recordUnsigned(customModId, info.name, info.source, part.id);
        }
        continue;
      }
      // Unrecognized `#osm1-<pack>-<kind>` or `#osm1-model-<pack>-*` fallback check.
      const modelMatch = /^#osm1-model-([a-z][a-z0-9]{1,39})-([a-z][a-z0-9_]{0,31})/.exec(unk);
      if (modelMatch) {
        const pack = modelMatch[1]!;
        if (!knownModelPacks.has(pack)) {
          diagnostics.push({
            key: `mod:missing-model-pack:${part.id}:${pack}`,
            kind: 'missing-pack',
            severity: 'error',
            title: `${partLabel}: missing model pack "${pack}"`,
            detail: `Tag ${unk} references model pack "${pack}", which is not installed or enabled.`,
            partIds: [part.id],
            modId: pack,
          });
        }
      }
    }
  }

  // Check companion.modPacks references for missing or unsigned packs.
  for (const ref of companion.modPacks ?? []) {
    const known =
      knownModIds.get(ref.id) ??
      knownDisplayPacks.get(ref.id) ??
      knownModelPacks.get(ref.id) ??
      knownVoicePacks.get(ref.id) ??
      knownKlaxonPacks.get(ref.id) ??
      knownNpcPacks.get(ref.id);
    if (!known) {
      if (!diagnostics.some((d) => d.modId === ref.id && (d.kind === 'missing-pack' || d.kind === 'missing-mod'))) {
        diagnostics.push({
          key: `mod:missing-companion-pack:${ref.id}`,
          kind: 'missing-pack',
          severity: 'warning',
          title: `Missing referenced pack "${ref.id}"`,
          detail: `Ship metadata references "${ref.id}" (${ref.version}), which is not installed locally.`,
          partIds: [],
          modId: ref.id,
        });
      }
    } else if (!known.signed) {
      recordUnsigned(ref.id, known.name, known.source, -1);
    }
  }

  // Emit deduplicated unsigned mod/pack informational warnings.
  for (const [id, entry] of unsignedRefs) {
    const origin = entry.isDev ? 'Dev mod folder (unsigned)' : 'Unsigned';
    diagnostics.push({
      key: `mod:unsigned:${id}`,
      kind: 'unsigned-mod',
      severity: 'warning',
      title: `${origin}: ${entry.name}`,
      detail: `Pack "${id}" is unsigned. ${UNSIGNED_MP_NOTE}`,
      partIds: entry.partIds,
      modId: id,
    });
  }

  return diagnostics;
}

export class Problems {
  /** The newest result, with the interior in it; `list` is null before the first. */
  checks: ChecksState;
  list: CauseView | null = null;
  /** Whether the details are unfolded, and whether the shape is checked too. */
  details = false;
  /** Whether what the user ignores is unfolded. */
  ignoredShown = false;
  shapeNotes = false;

  private host: DocumentHost;
  private offHost: () => void = () => undefined;
  /** The check result the interior was last asked for. */
  private asked: ChecksState['result'] = null;
  private openKey: string | null = null;
  private place: { key: string; at: number } | null = null;
  /** Where the next step goes when the place looked at is gone (mended): what took its place. */
  private resume = { row: 0, at: 0 };
  /** The points marked, as text; null while nothing of this list is. */
  private marked: string | null = null;
  private interior: ReadonlyMap<string, InteriorProblem> = new Map();
  private fixing = false;
  /** What the user ignores, as the list was made with it. */
  private ignored: api.Companion['ignored'];
  /** Diagnostics from the ship's mod tags, display faces, and installed mod catalog. */
  modDiagnostics: readonly ModDiagnostic[] = [];
  private modRegistry: ModFeatureRegistry;
  private offModRegistry: () => void;
  private readonly mends: Follower<'rooms'>;
  private readonly told = new Set<() => void>();

  constructor(private readonly ctx: WorkspaceContext) {
    this.host = ctx.session.host;
    this.checks = shownChecks(this.host);
    this.modRegistry = new ModFeatureRegistry();
    this.offModRegistry = this.modRegistry.onChange(() => {
      this.refreshModDiagnostics();
      this.tell();
    });
    this.mends = new Follower<'rooms'>({
      host: () => ctx.session.host,
      // Only while an open cause has a mend the interior knows: the answer costs a look at every room.
      ask: () => (this.opened?.problems.some(asksInterior) ? { kind: 'rooms' } : null),
      got: (view) => {
        this.interior = interiorByKey(view.problems);
        this.tell();
      },
    });
    this.follow();
    onShownChecks(() => this.refresh());
    ctx.session.onState(() => {
      if (ctx.session.host !== this.host) this.follow();
    });
  }

  /** Calls `fn` after anything here changed; answers what stops it. */
  onChange(fn: () => void): () => void {
    this.told.add(fn);
    return () => void this.told.delete(fn);
  }

  /** The cause that is open, or null. */
  get opened(): CauseRow | null {
    return this.openKey === null ? null : (this.rows(true).find((r) => r.key === this.openKey) ?? null);
  }

  /** The place looked at, by its number in the open cause; null while the cause is looked at as a whole. */
  get at(): number | null {
    const row = this.opened;
    return row && this.place ? placeNow(row.problems, this.place) : null;
  }

  /** What Drydock can mend of the open cause. */
  get remedies(): readonly CauseRemedy[] {
    return causeRemedies(this.opened?.problems ?? [], this.interior, this.host.design);
  }

  /** Opens a cause and looks at all of it; null, or the one that is open, closes it and takes its markers away. */
  open(key: string | null): void {
    if (this.ctx.view.busy()) return;
    const row = key === null || key === this.openKey ? null : this.rows(true).find((r) => r.key === key);
    this.place = null;
    if (!row) {
      this.openKey = null;
      this.mark([]);
      this.tell();
      return;
    }
    if (row.problems.length === 1) return this.goTo(row, 0);
    this.enter(row, 0);
    this.look(row.cause.parts, row.cause.points);
  }

  /** The next or previous place of the open cause, round and round. */
  step(by: 1 | -1): void {
    const row = this.opened;
    if (!row || this.ctx.view.busy()) return;
    this.goTo(row, nextIn(row.problems.length, this.at, this.resume.at, by));
  }

  /** Looks at the place looked at, or the first one: its part is picked then, for what is done with a pick. */
  show(): void {
    const row = this.opened;
    if (row && !this.ctx.view.busy()) this.goTo(row, this.at ?? 0);
  }

  /** The place looked at once more, after the camera was moved. */
  again(): void {
    const row = this.opened;
    if (!row || this.ctx.view.busy()) return;
    const { at } = this;
    if (at === null) this.look(row.cause.parts, row.cause.points);
    else this.goTo(row, at);
  }

  /** Next Problem and Previous Problem: from place to place through every cause but the details, on whatever tab. */
  walk(by: 1 | -1): void {
    const rows = this.rows(false);
    if (!rows.length || this.ctx.view.busy()) return;
    let n = rows.findIndex((r) => r.key === this.openKey);
    const from = n < 0 ? null : this.at;
    let at: number;
    if (n < 0) {
      n = nextIn(rows.length, null, this.resume.row, by);
      at = by > 0 ? 0 : rows[n]!.problems.length - 1;
    } else {
      const to = from === null ? nextIn(rows[n]!.problems.length, null, this.resume.at, by) : from + by;
      if (to >= 0 && to < rows[n]!.problems.length) at = to;
      else {
        n = nextIn(rows.length, n, n, by);
        at = by > 0 ? 0 : rows[n]!.problems.length - 1;
      }
    }
    const row = rows[n]!;
    this.goTo(row, at, TEXT.launch.at(causeWords(row.cause, row.problems[0]!.problem).title, this.where(row, at), at + 1, row.problems.length));
  }

  /** The parts at place `at` of a cause, in words; '' for what is about no part. */
  where(row: CauseRow, at: number): string {
    return placeParts(this.host.design, this.host.companion, row.problems[at]!.problem);
  }

  /** Whether there is anything to walk through; a sentence when not. */
  walks(): true | string {
    return this.rows(false).length ? true : this.list ? TEXT.launch.nothing : TEXT.launch.checking;
  }

  /** Mends the place looked at, or every place the remedy can. One undo step. */
  async fix(by: string, all: boolean): Promise<void> {
    const row = this.opened;
    const r = this.remedies.find((x) => x.by === by);
    if (!row || !r || this.fixing || this.ctx.view.busy()) return;
    const { at } = this;
    const which = all ? r.at : r.at.filter((i) => i === at);
    if (!which.length) return;
    this.fixing = true;
    try {
      await mend(this.ctx, r, which.map((i) => row.problems[i]!));
    } finally {
      this.fixing = false;
    }
  }

  /** Ignores the place looked at (or the cause's only one), or the whole kind on this ship. One undo step. */
  async ignore(all: boolean): Promise<boolean> {
    const row = this.opened;
    if (!row) return false;
    const one = placeMark(row, this.at);
    const marks = all ? row.cause.ignore.all : one ? [one] : [];
    if (!(await this.setIgnored(marks, true))) return false;
    this.ctx.status(TEXT.launch.nowIgnored);
    return true;
  }

  /** Has an ignored kind or place shown again. One undo step. */
  bringBack(row: IgnoredRow): Promise<boolean> {
    return this.setIgnored(row.ignored.marks, false);
  }

  private async setIgnored(marks: readonly api.IgnoreMark[], on: boolean): Promise<boolean> {
    if (!marks.length || this.fixing || this.ctx.view.busy()) return false;
    this.fixing = true;
    try {
      await this.host.companionEdit(api.setIgnored(marks, on));
      return true;
    } catch (e) {
      reportRefusal(e, this.ctx.status);
      return false;
    } finally {
      this.fixing = false;
    }
  }

  setIgnoredShown(on: boolean): void {
    this.ignoredShown = on;
    this.tell();
  }

  setDetails(on: boolean): void {
    this.details = on;
    this.tell();
  }

  setShapeNotes(on: boolean): void {
    this.shapeNotes = on;
    this.host.setShapeNotes(on).catch((e: unknown) => this.ctx.status(e instanceof Error ? e.message : String(e), 'problem'));
    this.tell();
  }

  /** Connects a shared `ModFeatureRegistry` so Launch diagnostics follow catalog refreshes immediately. */
  setModRegistry(registry: ModFeatureRegistry): void {
    if (this.modRegistry === registry) return;
    this.offModRegistry();
    this.modRegistry = registry;
    this.offModRegistry = registry.onChange(() => {
      this.refreshModDiagnostics();
      this.tell();
    });
    this.refreshModDiagnostics();
    this.tell();
  }

  getModRegistry(): ModFeatureRegistry {
    return this.modRegistry;
  }

  refreshModDiagnostics(): void {
    try {
      this.modDiagnostics = collectModDiagnostics(this.host.design, this.host.companion, this.modRegistry);
    } catch {
      this.modDiagnostics = [];
    }
  }

  /** Selects and frames a part referenced by a `Mods` group diagnostic. */
  selectModPart(partId: number): void {
    if (this.ctx.view.busy()) return;
    this.look([partId], []);
  }

  /** Runs the one-click quick fix for an invalid mod display face (single undo step). */
  async applyModQuickFix(diag: ModDiagnostic): Promise<void> {
    if (!diag.quickFix || diag.partIds.length === 0 || this.fixing || this.ctx.view.busy()) return;
    const partId = diag.partIds[0]!;
    const selection: api.UvSelection = { part: partId, include: 'all' };
    const edits: api.Edit[] = [];
    if (diag.quickFix === 'paint-and-glow') {
      edits.push(
        api.setFinish([selection], {
          paint: { spec: 1, a: 65535, r: 9252, g: 23644, b: 32896, pad: 0 },
          colorTheme: null,
        }),
      );
      edits.push(api.setFaceAttributes(partId, 'all', { selfIllumination: 1.0 }));
      edits.push(api.setCornerGlow([selection], [36, 92, 128]));
    } else if (diag.quickFix === 'enable-glow') {
      edits.push(api.setFaceAttributes(partId, 'all', { selfIllumination: 1.0 }));
      edits.push(api.setCornerGlow([selection], [255, 255, 255]));
    }
    if (edits.length === 0) return;
    this.fixing = true;
    try {
      const label = diag.quickFix === 'paint-and-glow' ? 'Paint & Enable Display Glow' : 'Enable Display Glow';
      await this.host.edit(label, api.handEdits(edits, this.host.companion));
      this.ctx.status(label);
    } catch (e) {
      reportRefusal(e, this.ctx.status);
    } finally {
      this.fixing = false;
    }
  }

  private rows(details: boolean): readonly CauseRow[] {
    return [...(this.list?.groups.flatMap((g) => g.rows) ?? []), ...(details ? (this.list?.details ?? []) : [])];
  }

  private follow(): void {
    const first = this.asked === null && this.list === null;
    this.offHost();
    this.host = this.ctx.session.host;
    const h = this.host;
    const offChange = h.onChange(() => {
      // At once, on every tab that shows or counts them: the check of this step comes later.
      if (h.companion.ignored !== this.ignored) ignoredChanged();
      this.refreshModDiagnostics();
      this.tell();
    });
    const offChecks = h.onChecks(() => {
      if (h.checks.result !== this.asked) {
        this.asked = h.checks.result;
        followInterior(() => this.ctx.session.host);
      }
      this.refresh();
    });
    this.offHost = () => {
      offChange();
      offChecks();
    };
    this.asked = h.checks.result;
    // A new design: the view drops its markers itself; the switch is carried over to the new design's checks.
    this.openKey = null;
    this.place = null;
    this.marked = null;
    this.resume = { row: 0, at: 0 };
    this.interior = new Map();
    followInterior(() => this.ctx.session.host);
    if (!first && this.shapeNotes) h.setShapeNotes(true).catch((e: unknown) => this.ctx.status(e instanceof Error ? e.message : String(e), 'problem'));
    this.refresh();
  }

  /** Reads the newest result. While a newer one is on its way, what is open and marked stays. */
  private refresh(): void {
    this.checks = shownChecks(this.host);
    this.list = causeRows(this.checks, shownCauses(this.host));
    const { ignored } = this.host.companion;
    if (this.list && (!this.checks.updating || ignored !== this.ignored)) this.settle();
    this.ignored = ignored;
    this.refreshModDiagnostics();
    this.mends.changed();
    this.tell();
  }

  /** What is open and marked follows the new list: a cause stays while its places come and go. */
  private settle(): void {
    if (this.openKey === null) return;
    const row = this.opened;
    if (!row) {
      this.openKey = null;
      this.place = null;
      this.mark([]);
      return;
    }
    const { at } = this;
    if (at === null) this.place = null;
    if (this.marked !== null) this.mark(at === null ? row.cause.points : (row.problems[at]!.problem.points ?? []));
  }

  private enter(row: CauseRow, at: number): void {
    this.openKey = row.key;
    this.resume = { row: Math.max(0, this.rows(false).findIndex((r) => r.key === row.key)), at };
    this.mends.changed();
  }

  private goTo(row: CauseRow, at: number, said = ''): void {
    const p = row.problems[at]!;
    this.place = { key: p.key, at };
    this.enter(row, at);
    this.look(p.problem.parts, p.problem.points ?? [], said);
  }

  /** Marks `points`. The view may have dropped them since (Esc): the same ones aren't put back by a new check. */
  private mark(points: readonly api.Vec3[]): void {
    const real = points.filter((q) => q.every((v) => Number.isFinite(v)));
    const now = real.length ? JSON.stringify(real) : null;
    if (now === this.marked) return;
    this.marked = now;
    this.ctx.view.showMarkers(real);
  }

  /**
   * Looks at a place: its parts in the design now and drawn are selected (hidden and locked ones framed but not selected),
   * its points marked and the view framed on both; what was left out is said in the status bar after `said`. What is about the whole
   * ship moves nothing.
   */
  private look(parts: readonly number[], points: readonly api.Vec3[], said = ''): void {
    const { view, selection, status } = this.ctx;
    this.marked = null;
    if (!parts.length && !points.length) {
      view.showMarkers([]);
      status(said);
      this.tell();
      return;
    }
    const d = this.host.design;
    const local = view.shown.local.ids;
    // A part of the game's side that is out of sight shows for as long as it is looked at; it can't be picked meanwhile.
    const peeked = view.shown.peek(parts);
    const flag = (id: number, test: (p: api.Part) => boolean): boolean => {
      const p = api.getPart(d, id);
      return p !== null && test(p);
    };
    const t = jumpTarget(
      { parts: [...parts], points: [...points] },
      (id) => api.getPart(d, id) !== null,
      (id) => view.scene.object(id) !== null,
      (ids) => view.scene.boxOf(ids),
      // Hidden and locked parts are framed but never selected: an edit on the selection must not reach them. Parts
      // outside local view are neither, and the status line names local view's key.
      { hidden: (id) => flag(id, api.isHidden), locked: (id) => flag(id, api.isLocked), outside: (id) => local !== null && !local.has(id), keymap: this.ctx.keymap() },
    );
    selection.set(t.select.filter((id) => !peeked.includes(id)));
    view.showMarkers([]);
    this.mark(t.points);
    if (t.frame) view.frameOn(t.frame);
    status([said, t.said, peeked.length ? TEXT.interior.problems.peeked : null].filter(Boolean).join(' ')); // after the selection, whose change clears the status message
    this.tell();
  }

  private tell(): void {
    for (const fn of [...this.told]) fn();
  }
}

let page: Problems | null = null;

/** The page's one list, there from the page's start (startPage). */
export function pageProblems(): Problems {
  if (!page) throw new Error('the problems are asked for before the page has started');
  return page;
}

// From the start and not from the tab's first showing: the number on the tab counts the interior's problems too.
onPageStart((ctx) => {
  const p = (page = new Problems(ctx));
  ctx.actions.register('problem.next', { available: () => p.walks(), run: () => p.walk(1) });
  ctx.actions.register('problem.previous', { available: () => p.walks(), run: () => p.walk(-1) });
});
