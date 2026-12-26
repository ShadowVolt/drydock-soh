// SPDX-License-Identifier: MIT
// A hull tool's picked rows filled from the selection, in the form the edit takes and in words for the row: faces as a
// face selector (Select Similar's short { like, by } while its pick is unchanged, as get_selection gives it), one edge
// as its two ends, edges as a list, a bridge end as faces or one open edge, a part as the active one and parts as the
// selection. A pick the row can't take is refused in words, naming what is picked. No DOM: tool-panel.ts asks this on
// each change of the selection while a row follows it.
//
// Prior art: Blender's operators read the current selection when they run; here the row keeps what it read, so a
// preview and its Apply name the same elements.
import type * as api from '@drydock-soh/core/api';
import { KEYMAP, withKeys, type Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { edgesOfFace, faceCount, type EditSelection } from './edit-selection';
import type { PickKind } from './tool-form';
import type { Topology } from '../../shared/packed-topology';

export type PickFrom = {
  edit: EditSelection | null;
  /** The selected parts (the tool's own kinds only: the panel leaves out what isn't a Hull or Mesh part). */
  parts: readonly number[];
  active: number | null;
  /** A part's name for the row ('Hull #3'); its id with # when left out. */
  label?: (id: number) => string;
  /** The part the tool edits (its Part row): a bridge end picked on another part names that part. */
  target?: number;
  /** The effective keymap, for the keys a refusal names (KEYMAP when left out). */
  keymap?: readonly Binding[];
  /**
   * The tool works on the points, lines and areas of a body (body/body-state.ts worksOnNet), and gets a pick on one by them. Any other is given what lies on them in
   * the part: stored faces, and for a curved line the edges it is drawn in.
   */
  net?: boolean;
};

export type Picked = { value: unknown; words: string } | { refused: string };

const R = TEXT.toolPanel.pickRefused;

/** The pick read as faces: the selector and how many faces it names; null for none. */
function facesOf(s: EditSelection, net: boolean): { selector: api.FaceSelector; count: number } | null {
  if (s.topology.areas) {
    const as = s.elementsAs('faces');
    if (!as || !('areas' in as)) return null;
    const faces = net ? [] : s.storedFaces();
    return net ? { selector: as, count: as.areas.length } : faces.length ? { selector: { faces }, count: as.areas.length } : null;
  }
  const sel = s.mode === 'faces' ? s.elements() : s.elementsAs('faces');
  if (!sel || !('faces' in sel || 'like' in sel)) return null;
  const list = s.mode === 'faces' ? s.picked : (sel as { faces: readonly number[] }).faces;
  return { selector: sel as api.FaceSelector, count: faceCount(s.topology, list) };
}

/** The pick read as edges, by index in the welded view (faces give their sides, points the edges between them). */
function edgesOf(s: EditSelection): number[] {
  if (s.mode === 'edges') return [...s.picked];
  const t = s.topology;
  if (s.mode === 'faces') return [...new Set(s.picked.flatMap((f) => edgesOfFace(t, f)))];
  const on = new Set(s.picked);
  return t.edges.flatMap(([a, b], i) => (on.has(a) && on.has(b) ? [i] : []));
}

/** The picked edges `es` as an edit names them. */
const refsOf = (s: EditSelection, es: readonly number[], net: boolean): api.EdgeRef[] => (s.topology.areas && !net ? s.storedEdges() : es.map((e) => s.edgeRef(e)));

/** Whether edge `e` has a face on one side only: an opening's rim. */
function isOpen(t: Topology, e: number): boolean {
  const on = new Set<number>();
  for (let f = 0; f < t.faces.length && on.size < 2; f++) if (edgesOfFace(t, f).includes(e)) on.add(t.face[f]!);
  return on.size === 1;
}

/** The part a part row takes: the active one when it is selected, else the only one selected; null for neither. */
const partOf = (from: PickFrom): number | null =>
  from.active !== null && from.parts.includes(from.active) ? from.active : from.parts.length === 1 ? from.parts[0]! : null;

/**
 * The value for a picked row of kind `kind` from the selection, with its words (TEXT.toolPanel.picked: '12 faces',
 * '1 edge', 'Hull #3'), or why the selection can't fill it. A cutter is the one selected part besides the active one
 * (as `{ part }`). Kinds picked another way (a plane, an axis, a point, a section, plates) are refused here; the gizmo
 * and the tools' own rows set them.
 */
export function pickValue(kind: PickKind, from: PickFrom): Picked {
  const name = from.label ?? ((id: number) => `#${id}`);
  const s = from.edit;
  switch (kind) {
    case 'part': {
      const id = partOf(from);
      return id === null ? { refused: R.noPart } : { value: id, words: name(id) };
    }
    case 'cutter': {
      // Cut's other part: the selection but the part a part row takes (the active one, or the lone one), which is cut.
      const cut = partOf(from);
      const others = from.parts.filter((id) => id !== cut);
      if (others.length === 1) return { value: { part: others[0]! }, words: name(others[0]!) };
      return { refused: others.length === 0 ? R.noCutter : R.cutters(others.length) };
    }
    case 'parts':
      if (!from.parts.length) return { refused: R.noPart };
      return { value: [...from.parts], words: from.parts.length === 1 ? name(from.parts[0]!) : TEXT.toolPanel.parts(from.parts.length) };
    case 'faces': {
      if (!s) return { refused: withKeys(R.noEdit('faces'), from.keymap ?? KEYMAP) };
      const f = facesOf(s, from.net === true);
      return f ? { value: f.selector, words: TEXT.toolPanel.picked(f.count, 'face') } : { refused: R.none('face') };
    }
    case 'edge': {
      if (!s) return { refused: withKeys(R.noEdit('edges'), from.keymap ?? KEYMAP) };
      const es = edgesOf(s);
      return es.length === 1 ? { value: s.edgeRef(es[0]!), words: TEXT.toolPanel.picked(1, 'edge') } : { refused: R.one(es.length) };
    }
    case 'edges': {
      if (!s) return { refused: withKeys(R.noEdit('edges'), from.keymap ?? KEYMAP) };
      const es = edgesOf(s);
      if (!es.length) return { refused: R.none('edge') };
      return { value: { edges: refsOf(s, es, from.net === true) }, words: TEXT.toolPanel.picked(es.length, 'edge') };
    }
    case 'bridgeEnd': {
      if (!s) return { refused: withKeys(R.noEdit('faces'), from.keymap ?? KEYMAP) };
      // Picked on another part than the one bridged: the end names it (only End B may, and core says so for End A).
      const away = from.target !== undefined && s.part !== from.target;
      const end = (v: object, words: string): Picked =>
        away ? { value: { part: s.part, ...v }, words: TEXT.toolPanel.pickedOn(words, name(s.part)) } : { value: v, words };
      if (s.mode === 'faces') {
        const f = facesOf(s, from.net === true);
        return f ? end({ region: f.selector }, TEXT.toolPanel.picked(f.count, 'face')) : { refused: R.bridgeNone };
      }
      const es = edgesOf(s);
      if (es.length === 0) return { refused: R.bridgeNone };
      if (es.length > 1) return { refused: R.bridgeMany(es.length) };
      if (!isOpen(s.topology, es[0]!)) return { refused: R.bridgeShut };
      return end({ opening: s.edgeRef(es[0]!) }, TEXT.toolPanel.picked(1, 'open edge'));
    }
    default:
      return { refused: TEXT.toolPanel.notByHand };
  }
}

/**
 * A picked value as row `n` holds it: a row whose edit takes a bare list of edges (bevel's edges, subdivide's sharp
 * edges) gets the list out of pickValue's { edges }; any other row takes the value as it is (an elements row keeps
 * { edges }, which says what kind they are).
 */
export function rowValue(n: { pick: PickKind; list?: true }, value: unknown): unknown {
  const v = value as { edges?: unknown } | null;
  return n.list && n.pick === 'edges' && v !== null && typeof v === 'object' && Array.isArray(v.edges) ? v.edges : value;
}

/** The select mode a kind is picked in, in edit mode; null for a kind picked in object mode or not from the selection. */
export function pickMode(kind: PickKind): 'faces' | 'edges' | null {
  if (kind === 'faces' || kind === 'bridgeEnd') return 'faces';
  if (kind === 'edge' || kind === 'edges') return 'edges';
  return null;
}

/**
 * Whether a row of kind `kind` following the selection follows on when edit mode goes from open (`was`) to open or
 * closed (`now`): a row filled from edit mode's pick stops following as edit mode closes, so it keeps the last pick
 * (the user may close it to judge the preview); one filled from the parts selection follows on.
 */
export const keepsFollowing = (kind: PickKind, edit: { was: boolean; now: boolean }): boolean => !(edit.was && !edit.now && pickMode(kind) !== null);

/** Whether a row of kind `kind` fills from the selection (pickValue answers it). */
export const fromSelection = (kind: PickKind): boolean => ['part', 'parts', 'faces', 'edge', 'edges', 'bridgeEnd', 'cutter'].includes(kind);

/**
 * The picked rows the pick fills as a tool's panel opens, and again as its key or menu entry is pressed with the panel
 * open, as Blender's operators take the pick each time they run: the first row of each kind the selection can fill. A
 * second row of a kind (bridge's End B) keeps what it holds.
 */
export function rowsFromPick<T extends { pick: PickKind }>(rows: readonly T[]): T[] {
  const kinds = new Set<PickKind>();
  return rows.filter((n) => {
    if (kinds.has(n.pick) || !fromSelection(n.pick)) return false;
    kinds.add(n.pick);
    return true;
  });
}

/** Which of Cut's rows follow the selection: both (the default while its panel is open), or the one Pick in view follows alone. */
export type CutFollow = 'both' | 'id' | 'cutter';

/**
 * Cut's rows from the selection, as Blender's Boolean takes the other selected object. With both following, the
 * active part (or the lone one) is cut and the one other selected part is the cutter; the cutter's form, while the
 * user hasn't chosen it (`form.chosen`), is Part when the selection gives a cutter and Shape when it doesn't. A row
 * Pick in view follows alone takes the selected part itself (a cutter refused when it is part `cut`, the one being cut)
 * and leaves the form as it is. Only the rows that follow are answered.
 */
export function cutFromSelection(
  from: PickFrom,
  rows: CutFollow,
  cut: number | null,
  form: { now: 0 | 1; chosen: boolean },
): { id?: Picked; cutter?: Picked; form: 0 | 1 } {
  if (rows === 'id') return { id: pickValue('part', from), form: form.now };
  if (rows === 'cutter') {
    const p = pickValue('part', from);
    if ('refused' in p) return { cutter: { refused: R.noCutter }, form: form.now };
    return { cutter: p.value === cut ? { refused: R.cutterIsCut } : { value: { part: p.value }, words: p.words }, form: form.now };
  }
  const cutter = pickValue('cutter', from);
  return { id: pickValue('part', from), cutter, form: form.chosen ? form.now : 'refused' in cutter ? 1 : 0 };
}

/**
 * Pick in view pressed on row `key`: it takes that row alone (Cut's two rows stop following together); pressed again
 * on the row it holds, it lets go, and on one of Cut's rows (`cut`) both rows go back to following the selection.
 */
export function togglePick(now: { following: string | null; cutFollows: boolean }, key: string, cut: boolean): { following: string | null; cutFollows: boolean } {
  return now.following === key ? { following: null, cutFollows: cut } : { following: key, cutFollows: false };
}

/** Which of a two-part tool's rows follow the selection: both (the default while its panel is open), or one alone. */
export type PairFollow = 'both' | 'a' | 'b';
/** Which two-part tool is asking: Fillet (first + second) or Conform to surface (part + target). */
export type PairKind = 'fillet' | 'conform';

/**
 * A two-part tool's two parts from the selection (Fillet, Conform to surface), as Cut's rows: with both following, the
 * active part (or the lone one) is the first, and the one other selected part the second. A row Pick in view follows
 * alone takes the selected part itself; the second refused when it is the first part (`first`). Only the rows that
 * follow are answered.
 */
export function pairFromSelection(from: PickFrom, rows: PairFollow, first: number | null, kind: PairKind = 'fillet'): { a?: Picked; b?: Picked } {
  const noOther = kind === 'conform' ? R.noTarget : R.noSecond;
  const many = kind === 'conform' ? R.targets : R.seconds;
  const same = kind === 'conform' ? R.targetIsPart : R.secondIsFirst;
  if (rows === 'a') return { a: pickValue('part', from) };
  if (rows === 'b') {
    const p = pickValue('part', from);
    if ('refused' in p) return { b: { refused: noOther } };
    return { b: p.value === first ? { refused: same } : p };
  }
  const a = pickValue('part', from);
  const others = from.parts.filter((id) => id !== partOf(from));
  const name = from.label ?? ((id: number) => `#${id}`);
  const b: Picked = others.length === 1 ? { value: others[0]!, words: name(others[0]!) } : { refused: others.length === 0 ? noOther : many(others.length) };
  return { a, b };
}

/** Whether row `n`, holding `value`, still holds what the pick gives now (pickValue, as rowValue puts it). */
export function samePick(n: { pick: PickKind; list?: true }, value: unknown, from: PickFrom): boolean {
  const r = pickValue(n.pick, from);
  return !('refused' in r) && JSON.stringify(rowValue(n, r.value)) === JSON.stringify(value);
}

/** Kinds whose value can name faces by index, which a step on the part renumbers (a bridge end's region). */
const byIndex = (kind: PickKind): boolean => kind === 'faces' || kind === 'bridgeEnd';

/**
 * The picked rows filled from edit mode's pick, kept meaning the same elements through steps on the design: an undo, or
 * Claude's edit to the part while the panel is open. Faces are held by index, and a step renumbers them. A row still
 * holding what edit mode's pick gives is filled again from that pick after the step, as edit mode carries it by
 * position (EditSelection.carryTo); a row that no longer matches the pick, or whose pick is gone (edit mode left and
 * opened again), can't be carried, and the panel closes. Edges are held by their ends' positions, so a row of them that
 * can't be carried keeps what it holds, and core says so if they are gone.
 *
 * Prior art: Blender's operator redo panel, which closes as soon as anything else changes the mesh.
 */
export class EditRows {
  private readonly rows = new Map<string, { kind: PickKind; sel: EditSelection; shape: unknown; same: boolean }>();

  /** Row `key` of kind `kind` was filled from pick `sel`, read on its part's shape `shape` (the part's faces). */
  filled(key: string, kind: PickKind, sel: EditSelection, shape: unknown): void {
    this.rows.set(key, { kind, sel, shape, same: true });
  }

  /** Row `key` holds something else now: emptied, or set another way. */
  dropped(key: string): void {
    this.rows.delete(key);
  }

  /** The user changed the pick (not a step's carry): `same(key)` says whether row `key` still holds what it gives. */
  picked(same: (key: string) => boolean): void {
    for (const [key, r] of this.rows) r.same = same(key);
  }

  /**
   * After a step: close the panel with a line when a part the tool edits is gone (`targets`, as `gone` says) or a row
   * naming faces can't be carried; otherwise the rows to fill again from the pick (`sel`, already carried). `shapeOf`
   * gives a part's faces now, the same object while the part is unchanged.
   */
  afterStep(o: { targets: readonly number[]; gone: (id: number) => boolean; sel: EditSelection | null; shapeOf: (part: number) => unknown }): { close: string } | { refill: string[] } {
    if (o.targets.some(o.gone)) return { close: TEXT.toolPanel.partGone };
    const refill: string[] = [];
    for (const [key, r] of this.rows) {
      const shape = o.shapeOf(r.sel.part);
      if (shape === r.shape) continue;
      if (r.same && o.sel === r.sel && shape !== null) {
        r.shape = shape;
        refill.push(key);
      } else if (byIndex(r.kind)) return { close: TEXT.toolPanel.pickLost };
      else r.shape = shape;
    }
    return { refill };
  }
}

/**
 * Which steps on the design a tool's panel takes in (EditRows.afterStep), and when. The panel's own Apply makes a step
 * it leaves alone, as the panel closes after it; but a step landing while Apply commits is what makes Apply refuse (a
 * step between the preview and the commit), and the panel stays open then, so that step is taken in after the refusal.
 */
export class StepGate {
  /** Apply is committing. */
  applying = false;
  /** The design as of the last step taken in. */
  private seen: unknown;

  constructor(design: unknown) {
    this.seen = design;
  }

  /** Whether `design` is the one last taken in: a change of the pick now is the user's, not a step's carry. */
  between(design: unknown): boolean {
    return design === this.seen;
  }

  /** A step came, leaving `design`: whether to take it in now (not while Apply commits). */
  take(design: unknown): boolean {
    if (this.applying) return false;
    this.seen = design;
    return true;
  }

  /** Apply was refused, the design now `design`: whether a step came meanwhile, to take in now. */
  refused(design: unknown): boolean {
    this.applying = false;
    return design !== this.seen;
  }
}
