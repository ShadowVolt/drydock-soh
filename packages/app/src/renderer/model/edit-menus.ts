// SPDX-License-Identifier: MIT
// Edit mode's floating select menus, Select Similar (Shift+G in edit mode) and Select Linked (Shift+L in object mode),
// as Blender's menus of the same names list their measures. The entries and which are on are worked out here without
// the DOM; FloatingMenu draws them at the pointer. Merge (M) and Delete (X or Delete) in edit mode are drawn the same
// way.
//
// Prior art: Blender's Select Similar (faces: by material, by colour, by every setting), Select Linked (objects: by
// material), Merge (At Center, At First, At Last, Collapse, By Distance; At First and At Last only with vertices
// picked one by one) and Delete (Vertices, Edges, Faces, then Dissolve Vertices, Edges and Faces, then Edge Collapse;
// its Only Edges & Faces, Only Faces, Limited Dissolve and Edge Loops are left out). An entry that can't act is greyed
// and says why, never left to do nothing.
import * as api from '@drydock-soh/core/api';
import type { Units } from '../../shared/ipc';
import { KEYMAP, withKeys, type Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { formatLength, toDisplay } from '../units';
import type { StatusFn } from '../status-message';
import type { ElementMode } from './edit-selection';
import { commitEditsOrReport } from '../workspaces';
import { bitsOf, partRows, rowOf } from '../view/part-rows';
import type { ModCategory } from '../../shared/mods/protocol';
import type { RegisteredModObject } from '../mods/feature-registry';
import {
  formatAnimTag,
  formatCustomTag,
  formatDisplayTag,
  formatLightTag,
  formatModelTag,
  parseGroupTags,
  type ModParamValue,
} from '../mods/tag-codec';

/** One entry of a floating menu: its label, whether it is on, and when it isn't, why (its tooltip). */
export interface MenuChoice<Id extends string = string> {
  id: Id;
  label: string;
  enabled: boolean;
  why?: string;
  /** What an entry that can run does, as its tooltip. */
  tip?: string;
  /** A value typed in the entry's row (Merge By distance's length): its starting text and its tooltip. */
  field?: { value: string; tip: string };
  /**
   * The entry's key, shown at its right: with `code`, the key picks the entry while the menu is open (the tool menu's
   * letters); without, it is the key that opens the same thing from the view (a hull tool's).
   */
  key?: { code?: string; shown: string };
  /** A line above the entry, starting a new group (the Delete menu's dissolves). */
  separator?: boolean;
  /** A word over the entry, for it and those that follow. */
  heading?: string;
  /** The entry for where things are now (Undo History's current step): drawn marked. */
  current?: boolean;
}

/**
 * Select Similar's entries: on only in faces mode with a face picked (`picked` the number picked in the mode). The
 * reason names the face select key from `keymap`, the effective keymap.
 */
export function similarChoices(mode: ElementMode, picked: number, keymap: readonly Binding[] = KEYMAP): MenuChoice<api.SimilarBy>[] {
  const on = mode === 'faces' && picked > 0;
  const entries: [api.SimilarBy, string][] = [
    ['paint', TEXT.edit.byPaint],
    ['material', TEXT.edit.byMaterial],
    ['attributes', TEXT.edit.byAttributes],
  ];
  return entries.map(([id, label]) => (on ? { id, label, enabled: true } : { id, label, enabled: false, why: withKeys(TEXT.edit.similarNeedsFaces, keymap) }));
}

/**
 * Palette slot `slot` as the palette names it: its library texture's name, a custom image's name (or "custom image"),
 * or "empty". Read from the slot as core's slotReport reads what it holds (a custom image is one of 24 bytes or more),
 * without slotReport: that also looks for a library texture each image matches, which reads and decodes the whole
 * library, seconds of work on the page's thread for a name.
 */
export function slotName(d: api.Design, slot: number): string {
  const s = d.palette[slot];
  if (s?.image && s.image.length >= 24) return s.imageName || TEXT.edit.customImage;
  return (s && api.TEXTURE_LIBRARY.find((t) => t.id === s.texLibId)?.name) ?? TEXT.edit.emptySlot;
}

/** A Select Linked entry: the parts it selects, and the see-through hull parts out of sight on the same slots, which it doesn't. */
export type LinkedChoice = MenuChoice & { parts: readonly number[]; unseen?: readonly number[] };

/**
 * Select Linked's entries for active part `active`: Material (the parts on any slot the active part's faces show,
 * every state counted, as core's slotsOfPart and partsOnSlots match them), then one entry per slot it uses. With no
 * active part, or one with no faces, the one Material entry is greyed and says why. Parts in `skip` (hidden, locked or
 * outside local view: part-flags.ts unpickable) are never taken; `clear` are the see-through hull parts out of sight.
 */
export function linkedChoices(d: api.Design, active: number | null, skip: ReadonlySet<number> = new Set(), clear: ReadonlySet<number> = new Set()): LinkedChoice[] {
  const slots = active === null || !rowOf(d, active) ? [] : api.slotsOfPart(d, active);
  if (!slots.length) return [{ id: 'material', label: TEXT.edit.everyMaterial, enabled: false, why: TEXT.edit.linkedNeedsPart, parts: [] }];
  const on = (ss: readonly number[]): Pick<LinkedChoice, 'parts' | 'unseen'> => {
    const all = api.partsOnSlots(d, ss);
    return { parts: all.filter((id) => !skip.has(id)), unseen: all.filter((id) => clear.has(id)) };
  };
  return [
    { id: 'material', label: TEXT.edit.everyMaterial, enabled: true, ...on(slots) },
    ...slots.map((s) => ({ id: `slot${s}`, label: TEXT.edit.slot(s, slotName(d, s)), enabled: true, ...on([s]) })),
  ];
}

/**
 * The selection Select Linked leaves: `parts` with the active part kept and still active (last), so the result never
 * drops it.
 */
export function linkedSelection(parts: readonly number[], active: number): number[] {
  return [...parts.filter((p) => p !== active), active];
}

/** Merge's entries. */
export type MergeId = 'centre' | 'first' | 'last' | 'collapse' | 'distance';

/**
 * Merge's entries, in Blender's order: At centre, At first, At last, Collapse and By distance (which takes a length,
 * typed in the menu). At first and At last need points picked one by one: greyed in edges and faces mode
 * (TEXT.edit.firstLastNeedPoints), and in points mode while the pick order isn't known (`orderKnown`,
 * EditSelection.orderKnown; TEXT.edit.firstLastNeedOrder), as Blender leaves them out then. By distance works on the
 * picked points only, as Blender's does. With nothing picked (`picked`, the number picked in the mode) every entry is
 * greyed with TEXT.edit.nothingPicked. Keys named in a reason come from `keymap`, the effective keymap.
 */
export function mergeChoices(mode: ElementMode, picked: number, orderKnown = true, units: Units = 'm', keymap: readonly Binding[] = KEYMAP): MenuChoice<MergeId>[] {
  const none = picked > 0 ? null : TEXT.edit.nothingPicked;
  const on = (id: MergeId, label: string): MenuChoice<MergeId> => (none ? { id, label, enabled: false, why: none } : { id, label, enabled: true });
  const ends = (id: 'first' | 'last', label: string): MenuChoice<MergeId> => {
    if (none) return on(id, label);
    if (mode !== 'points') return { id, label, enabled: false, why: withKeys(TEXT.edit.firstLastNeedPoints, keymap) };
    if (!orderKnown) return { id, label, enabled: false, why: TEXT.edit.firstLastNeedOrder };
    return { id, label, enabled: true };
  };
  return [
    on('centre', TEXT.edit.atCentre),
    ends('first', TEXT.edit.atFirst),
    ends('last', TEXT.edit.atLast),
    on('collapse', TEXT.edit.collapse),
    { ...on('distance', TEXT.edit.byDistance), field: { value: mergeDistanceText(units), tip: TEXT.edit.distanceTip } },
  ];
}

/** By distance's starting length: 0.1 mm, Blender's default. */
export const MERGE_DISTANCE_FT = 0.1 / 304.8;

/** MERGE_DISTANCE_FT in the unit shown, with the decimals it needs: "0.0001 m", "0.0003281 ft". */
export function mergeDistanceText(units: Units): string {
  return formatLength(MERGE_DISTANCE_FT, units, units === 'm' ? 4 : 7);
}

/**
 * The line a hand merge puts in the status bar, as Blender's "Removed N vertices": the points it took away, read from
 * core's merge note ("merged 3 points into 1" removed 2); under live symmetry, the kept half's count, said as such.
 * Null for any other note, so other routine notes stay unsaid.
 */
export function mergedLine(notes: readonly string[]): string | null {
  // Under live symmetry the merge ran on the kept half, and the rebuild mirrored it (core's "half rebuilt" note).
  const mirrored = notes.some((n) => /^part \d+: the [+-][xyz] half rebuilt from the [+-][xyz] half/.test(n));
  for (const n of notes) {
    const m = /^merged (\d+) points? into (\d+)$/.exec(n);
    if (m) return (mirrored ? TEXT.edit.removedPointsMirrored : TEXT.edit.removedPoints)(Number(m[1]) - Number(m[2]));
  }
  return null;
}

/**
 * The status bar for a merge by distance: core's warning when nothing was close enough names the distance in mm
 * ("nothing within 2000 mm"); the bar names it in the unit shown, as the field does ("nothing within 2 m"), with core's
 * whole note kept as the tooltip. Anything else passes as it is.
 */
export function byDistanceStatus(status: StatusFn, distanceFt: number, units: Units): StatusFn {
  return (text, kind, title) =>
    kind === 'warning' && text.startsWith('nothing within ')
      ? status(TEXT.edit.nothingWithin(`${Number(toDisplay(distanceFt, units).toFixed(units === 'm' ? 4 : 7))} ${units}`), kind, title)
      : status(text, kind, title);
}

/** The Delete menu's entries. */
export type DeleteId = 'points' | 'edges' | 'faces' | 'dissolvePoints' | 'dissolveEdges' | 'dissolveFaces' | 'collapse';

/**
 * The Delete menu's entries, in Blender's order: Points, Edges and Faces, then (after a line) Dissolve points, edges and
 * faces, then Collapse. Each acts on the pick read in its own kind (EditSelection.elementsAs), in any select mode, as
 * Blender's do. With nothing picked (`picked`, the number picked in the mode) every entry is greyed with
 * TEXT.edit.nothingPicked. The select mode doesn't change them: Blender offers every entry in each.
 */
export function deleteChoices(_mode: ElementMode, picked: number): MenuChoice<DeleteId>[] {
  const none = picked > 0 ? null : TEXT.edit.nothingPicked;
  const on = (id: DeleteId, label: string, separator = false): MenuChoice<DeleteId> => ({
    id,
    label,
    ...(none ? { enabled: false, why: none } : { enabled: true }),
    ...(separator ? { separator } : {}),
  });
  return [
    on('points', TEXT.edit.deletePoints),
    on('edges', TEXT.edit.deleteEdges),
    on('faces', TEXT.edit.deleteFaces),
    on('dissolvePoints', TEXT.edit.dissolvePoints, true),
    on('dissolveEdges', TEXT.edit.dissolveEdges),
    on('dissolveFaces', TEXT.edit.dissolveFaces),
    on('collapse', TEXT.edit.collapse),
  ];
}

/**
 * Mesh › Dissolve…'s entries: the Delete menu's three dissolves (Dissolve points, edges and faces), on with something
 * picked, as deleteChoices'.
 */
export function dissolveChoices(mode: ElementMode, picked: number): MenuChoice<DeleteId>[] {
  return deleteChoices(mode, picked).flatMap((c) => {
    if (!c.id.startsWith('dissolve')) return [];
    const own = { ...c };
    delete own.separator; // the first entry here, with no line above it
    return [own];
  });
}

/** A Select menu entry of the Surface header: the faces it selects are core's facesWhere for `by`. */
export type SelectByChoice = MenuChoice & { by: api.FacesWhere };

/** The system a surface effect number belongs to, as the System row names it, with the number for the numbered ones. */
export function effectName(e: number): string {
  const s = TEXT.surface.systems;
  if (e >= 1 && e <= 4) return `${s.ftl} ${e}`;
  if (e >= 10 && e <= 19) return `${s.transporter} ${e - 9}`;
  if (e >= 20 && e <= 29) return `${s.weapon} ${e - 19}`;
  const one: Record<number, string> = { 5: s.lifeSupport, 6: s.maneuver, 7: s.powerPlant, 8: s.sensor, 9: s.shield, 30: s.capacitor };
  return one[e] ?? String(e);
}

/** `rgb` (0-255 each) as #RRGGBB. */
export const hexOf = (rgb: readonly [number, number, number]): string => `#${rgb.map((x) => Math.round(x).toString(16).padStart(2, '0')).join('').toUpperCase()}`;

/**
 * The Surface header's Select menu (design 2026-12-14 §5.1: by texture, slot, paint, effect and look, beside Select
 * Similar and Select Linked): each texture of the list, each slot and surface effect the design's faces use (the slots
 * as the faces show them, the effects as they are stored: the part table's), the paint of a face picked now (`picked.paint`; greyed with why when there is none) and
 * each named look. What an entry selects is core's facesWhere, every part and state.
 */
export function selectByChoices(d: api.Design, c: api.Companion, picked: { paint?: readonly [number, number, number] } = {}): SelectByChoice[] {
  const t = TEXT.surface.selectBy;
  const slots = new Set<number>();
  const effects = new Set<number>();
  for (const p of partRows(d)) {
    if (rowOf(d, p.id) !== p) continue;
    for (const e of bitsOf(p.effects)) effects.add(e);
    // The slot each face shows, as the game shows it.
    for (const s of bitsOf(p.slots)) slots.add(s);
  }
  const out: SelectByChoice[] = api.surfaceOf(d, c).textures.map((x) => ({ id: `texture:${x.id}`, label: t.texture(x.name), enabled: true, by: { texture: x.id } }));
  [...slots].sort((a, b) => a - b).forEach((s, i) => out.push({ id: `slot:${s}`, label: t.slot(s), enabled: true, by: { slot: s }, ...(i === 0 ? { separator: true } : {}) }));
  out.push(picked.paint ? { id: 'paint', label: t.paint(hexOf(picked.paint)), enabled: true, by: { paint: [...picked.paint] as unknown as api.Rgb }, separator: true } : { id: 'paint', label: t.paint('…'), enabled: false, why: t.noPaint, by: {}, separator: true });
  [...effects].sort((a, b) => a - b).forEach((e) => out.push({ id: `effect:${e}`, label: t.effect(effectName(e)), enabled: true, by: { effect: e } }));
  (Object.keys(api.LOOKS) as api.LookName[]).forEach((l, i) => out.push({ id: `look:${l}`, label: t.look(TEXT.surface.looks[l] ?? l), enabled: true, by: { look: l }, ...(i === 0 ? { separator: true } : {}) }));
  return out;
}

/** The faces a Select menu entry picks: core's facesWhere, one entry a mesh, every part and state. */
export function selectBy(d: api.Design, c: api.Companion, by: api.FacesWhere): api.UvSelection[] {
  return api.facesWhere(d, c, by);
}

/** An entry for picked faces (Surface B Task 5): a Detail weight, or Own or Share texels. */
export type SurfaceFaceId = 'detail:high' | 'detail:normal' | 'detail:low' | 'own' | 'share';

/**
 * What the right-click menu has for picked faces (design 2026-12-14 §5.3), as Finish has it: Detail High, Normal
 * and Low (a scale on the faces' texels per foot when unwrapped for painting or packed), then Own texels and Share
 * texels (whether the faces keep texels apart from their mirror image when unwrapped for painting).
 * Greyed with why while no face is picked (`picked`).
 * The Select menu's "Faces still on flat paint" waits for Surface C's paint layers (slot: Surface C, the task that
 * brings its paint layers).
 */
export function surfaceFaceChoices(picked: number): MenuChoice<SurfaceFaceId>[] {
  const t = TEXT.surface.uv.face;
  const none = picked > 0 ? null : TEXT.surface.uv.noFaces;
  const on = (id: SurfaceFaceId, label: string, why: string, separator = false): MenuChoice<SurfaceFaceId> => ({
    id,
    label,
    ...(none ? { enabled: false, why: none } : { enabled: true, why }),
    ...(separator ? { separator } : {}),
  });
  return [
    on('detail:high', t.detail.high, t.detailTip),
    on('detail:normal', t.detail.normal, t.detailTip),
    on('detail:low', t.detail.low, t.detailTip),
    on('own', t.own, t.ownTip, true),
    on('share', t.share, t.ownTip),
  ];
}

/** The one edit entry `id` makes on `faces`, with its undo label: setDetail or setOwnTexels. */
export function surfaceFaceEdit(id: SurfaceFaceId, faces: readonly api.UvSelection[]): { label: string; edit: api.Edit } {
  const t = TEXT.surface.uv.face;
  if (id === 'own' || id === 'share') return { label: id === 'own' ? t.steps.own : t.steps.share, edit: api.setOwnTexels(faces, id === 'own') };
  const w = id.slice('detail:'.length) as 'high' | 'normal' | 'low';
  return { label: t.steps.detail(t.detail[w].replace(/^[^:：]*[:：]\s*/, '')), edit: api.setDetail(faces, w) };
}

/** Runs face menu entry `id` on `faces` as one step through `host`. True when it was made. */
export async function runSurfaceFace(host: Parameters<typeof commitEditsOrReport>[0], id: SurfaceFaceId, faces: readonly api.UvSelection[], status: StatusFn): Promise<boolean> {
  if (!faces.length) {
    status(TEXT.surface.uv.noFaces);
    return false;
  }
  const { label, edit } = surfaceFaceEdit(id, faces);
  return (await commitEditsOrReport(host, label, [edit], status)) === null;
}

/** The kinds of lens Make Lens offers, as the game's Make menu (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:3382-3419). */
export type LensKind = 'light' | 'nav' | 'beacon' | 'strobe';

/** The lens menu's entries: all on with a part picked (`parts` the number of parts that can turn), else greyed with why. */
export function lensChoices(parts: number): MenuChoice<LensKind>[] {
  const t = TEXT.surface.marks.lens;
  return (['light', 'nav', 'beacon', 'strobe'] as const).map((id) => ({ id, label: t.kinds[id], ...(parts > 0 ? { enabled: true } : { enabled: false, why: t.needsParts }) }));
}

/**
 * Mirror Twin's edits for parts `ids`: each across the plane it is kept symmetric about, else across the ship's
 * centerline (X). Unlike Duplicate Linked, the copy's text and pictures read right on its side.
 */
export function mirrorTwinEdits(c: api.Companion, ids: readonly number[]): api.Edit[] {
  return ids.map((id) => (c.symmetry?.[String(id)] ? api.mirrorTwin(id) : api.mirrorTwin(id, { axis: 'x' })));
}

/** Menu IDs for the `Mod Motion` section in `Moving Parts`. */
export type ModMotionMenuId = 'modMotion.add' | 'modMotion.edit' | 'modMotion.play' | 'modMotion.remove';

/** Eligibility of the current selection for `Moving Parts → Mod Motion`. */
export interface ModMotionSelectionInfo {
  readonly eligible: boolean;
  readonly hasAnim: boolean;
  readonly partId: number | null;
  readonly why?: string;
}

/** Checks whether `ids` is a single `Mesh` or `Hull` part and whether it already carries `#osm1-anim-...`. */
export function modMotionSelection(d: api.Design, ids: readonly number[]): ModMotionSelectionInfo {
  if (ids.length !== 1) {
    return { eligible: false, hasAnim: false, partId: null, why: 'Select a single Mesh or Hull part.' };
  }
  const id = ids[0]!;
  const row = rowOf(d, id);
  if (!row || (row.typeName !== 'Mesh' && row.typeName !== 'Hull')) {
    return { eligible: false, hasAnim: false, partId: null, why: 'Mod Motion requires a Mesh or Hull part.' };
  }
  const parsed = parseGroupTags(row.group);
  return { eligible: true, hasAnim: parsed.anim !== null, partId: id };
}

/** Entries for the `Mod Motion` section in `Moving Parts`. */
export function modMotionMenuChoices(sel: ModMotionSelectionInfo, playing: boolean): MenuChoice<ModMotionMenuId>[] {
  const notEligible = sel.why ?? 'Select a single Mesh or Hull part.';
  return [
    {
      id: 'modMotion.add',
      label: 'Add Motion…',
      heading: 'Mod Motion',
      separator: true,
      enabled: sel.eligible && !sel.hasAnim,
      ...(sel.eligible && !sel.hasAnim ? { tip: 'Attach an #osm1-anim- motion to the selected part' } : { why: sel.eligible ? 'Selected part already has a motion tag.' : notEligible }),
    },
    {
      id: 'modMotion.edit',
      label: 'Edit Motion…',
      enabled: sel.eligible && sel.hasAnim,
      ...(sel.eligible && sel.hasAnim ? { tip: 'Edit the selected part\'s motion tag' } : { why: sel.eligible ? 'Selected part has no motion tag.' : notEligible }),
    },
    {
      id: 'modMotion.play',
      label: playing ? 'Stop Mod Motion' : 'Play Mod Motion',
      enabled: true,
      current: playing,
      tip: 'Toggle live mod motion playback in the viewport',
    },
    {
      id: 'modMotion.remove',
      label: 'Remove Motion',
      enabled: sel.eligible && sel.hasAnim,
      ...(sel.eligible && sel.hasAnim ? { tip: 'Remove the #osm1-anim- tag from the selected part' } : { why: sel.eligible ? 'Selected part has no motion tag.' : notEligible }),
    },
  ];
}

const MOD_CATEGORY_ORDER: readonly ModCategory[] = ['displays', 'lights', 'models', 'audio', 'effects', 'motion', 'utility'];
const MOD_CATEGORY_LABELS: Readonly<Record<ModCategory, string>> = {
  displays: 'Displays & Holograms',
  lights: 'Lights',
  models: '3D Models',
  audio: 'Audio & Effects',
  effects: 'Audio & Effects',
  motion: 'Motion',
  utility: 'Other Mods',
};

/** Filters and groups registered placeable mod objects for the `Add → Mod Object…` floating picker. */
export function modObjectChoices(objects: readonly RegisteredModObject[], query = ''): MenuChoice[] {
  const q = query.trim().toLowerCase();
  const filtered = q
    ? objects.filter((obj) =>
        obj.name.toLowerCase().includes(q)
        || obj.modName.toLowerCase().includes(q)
        || obj.category.toLowerCase().includes(q)
        || obj.description.toLowerCase().includes(q),
      )
    : [...objects];

  filtered.sort((a, b) => {
    const ca = MOD_CATEGORY_ORDER.indexOf(a.category);
    const cb = MOD_CATEGORY_ORDER.indexOf(b.category);
    if (ca !== cb) return ca - cb;
    return a.name.localeCompare(b.name);
  });

  let lastHeading = '';
  return filtered.map((obj) => {
    const heading = MOD_CATEGORY_LABELS[obj.category] ?? 'Other Mods';
    const showHeading = heading !== lastHeading;
    lastHeading = heading;
    return {
      id: obj.qualifiedId,
      label: obj.name,
      enabled: true,
      tip: `${obj.description} (${obj.modName})`,
      ...(showHeading ? { heading } : {}),
    };
  });
}

/** Builds the default tag token attached to a newly placed mod object. */
export function buildModObjectPlacementTag(obj: RegisteredModObject): string {
  const defaults: Record<string, ModParamValue> = {};
  for (const p of obj.params) {
    defaults[p.id] = p.type === 'pack-ref' ? (p.default ?? '') : p.default;
  }
  switch (obj.tag.family) {
    case 'display': {
      const pfx = obj.tag.prefix;
      if (pfx.startsWith('#osd1-')) {
        return formatDisplayTag({
          kind: pfx.slice(6),
          look: defaults['look'] !== undefined ? Number(defaults['look']) : 0,
          high: Boolean(defaults['high']),
          scale100: defaults['scale'] !== undefined ? Number(defaults['scale']) : 100,
          up: Boolean(defaults['up']),
        });
      }
      if (pfx.startsWith('#osm1-')) {
        const rest = pfx.slice(6);
        const dash = rest.indexOf('-');
        if (dash > 0) {
          return formatDisplayTag({
            pack: rest.slice(0, dash),
            kind: rest.slice(dash + 1),
            look: defaults['look'] !== undefined ? Number(defaults['look']) : 0,
            high: Boolean(defaults['high']),
            scale100: defaults['scale'] !== undefined ? Number(defaults['scale']) : 100,
            up: Boolean(defaults['up']),
          });
        }
      }
      return obj.tag.prefix;
    }
    case 'anim':
      return formatAnimTag({
        motion: 'spin',
        axis: (defaults['axis'] as 'x' | 'y' | 'z' | undefined) ?? 'z',
        speedTenths: 60,
        trigger: (defaults['trigger'] as 'always' | 'pwr' | 'ftl' | 'alert' | 'gear' | 'seat' | 'dmg' | undefined) ?? 'always',
        pivot: 'c',
      });
    case 'light': {
      const hex = typeof defaults['color'] === 'string' ? defaults['color'] : 'ffe0a0';
      return formatLightTag({
        hexRgb: hex,
        rangeFt: defaults['range'] !== undefined ? Number(defaults['range']) : 20,
        behavior: 'on',
      });
    }
    case 'model': {
      const rest = obj.tag.prefix.startsWith('#osm1-model-') ? obj.tag.prefix.slice(12) : '';
      const dash = rest.indexOf('-');
      if (dash > 0) {
        return formatModelTag({
          pack: rest.slice(0, dash),
          rigId: rest.slice(dash + 1),
          trigger: (defaults['trigger'] as 'always' | 'pwr' | 'ftl' | 'alert' | 'gear' | 'seat' | 'dmg' | undefined) ?? 'always',
        });
      }
      return obj.tag.prefix;
    }
    case 'custom': {
      const res = formatCustomTag(obj, defaults);
      return res.ok ? res.tag : obj.tag.prefix;
    }
  }
}

/** Transforms generated fallback faces so their local `+Z` faces `normal` at position `at` (with optional offset). */
export function placeModFaces(
  faces: readonly api.Face[],
  at: readonly [number, number, number],
  normal: readonly [number, number, number] = [0, 0, 1],
  normalOffsetFt = 0,
): api.Face[] {
  const nLen = Math.hypot(normal[0], normal[1], normal[2]);
  const nz: [number, number, number] = nLen > 1e-6 ? [normal[0] / nLen, normal[1] / nLen, normal[2] / nLen] : [0, 0, 1];
  const ref: [number, number, number] = Math.abs(nz[2]) < 0.9 ? [0, 0, 1] : [0, 1, 0];
  // Orthonormal basis [nx, ny, nz]
  const cross = (a: readonly [number, number, number], b: readonly [number, number, number]): [number, number, number] => [
    a[1] * b[2] - a[2] * b[1],
    a[2] * b[0] - a[0] * b[2],
    a[0] * b[1] - a[1] * b[0],
  ];
  const uxRaw = cross(ref, nz);
  const uLen = Math.hypot(uxRaw[0], uxRaw[1], uxRaw[2]);
  const nx: [number, number, number] = uLen > 1e-6 ? [uxRaw[0] / uLen, uxRaw[1] / uLen, uxRaw[2] / uLen] : [1, 0, 0];
  const ny = cross(nz, nx);

  const ox = at[0] + nz[0] * normalOffsetFt;
  const oy = at[1] + nz[1] * normalOffsetFt;
  const oz = at[2] + nz[2] * normalOffsetFt;

  const rotVec = (v: readonly [number, number, number]): [number, number, number] => [
    nx[0] * v[0] + ny[0] * v[1] + nz[0] * v[2],
    nx[1] * v[0] + ny[1] * v[1] + nz[1] * v[2],
    nx[2] * v[0] + ny[2] * v[1] + nz[2] * v[2],
  ];

  return faces.map((f) => ({
    ...f,
    tris: f.tris.map((tri) =>
      tri.map((v) => {
        const rp = rotVec(v.pos);
        const rn = rotVec(v.normal);
        return {
          ...v,
          pos: [ox + rp[0], oy + rp[1], oz + rp[2]] as [number, number, number],
          normal: rn,
        };
      }),
    ),
  }));
}
