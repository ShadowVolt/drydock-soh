// SPDX-License-Identifier: MIT
// Turret pieces by hand (Systems S2 Task 3): with one turret selected, the item panel's Piece choice says whether G, R,
// S and the handles act on the whole turret (S1's move) or on one piece of it, its base, gun, gunner screen or gunner's
// place, through api.moveTurretPiece, one undo step for a drag. The choice belongs to the selection: another selection
// puts it back to Whole. Each piece turns and scales about its own point (core's turretPiecePivots) unless the header's
// Pivot names another. While a session runs, the view draws the turret as the move would leave it (the piece moved, the
// rest as it was) in place of the turret itself; Esc puts the turret back, and confirming is the one undo step.
import * as api from '@drydock-soh/core/api';
import { drop } from '@drydock-soh/core-rs';
import { questions } from '../../shared/questions';
import type { TransformMode, TransformSession, TransformStart } from './transform';
import type { PivotPlan } from './pivot';
import type { PivotKind } from './transform-choices';
import type { ShipScene } from './ship-scene';
import type { DragStart } from './press';
import type { Selection } from './picking';
import { noAnswer } from '../core-log';
import { acrossOf } from './drawn-forms';
import { pastStates } from '../past-states';

/** The pieces a user can choose: the whole turret, or one of core's four (api.TURRET_PIECES). */
export type PieceChoice = 'whole' | api.TurretPiece;
/** Every choice in the order the panel lists them. */
export const PIECE_CHOICES: readonly PieceChoice[] = Object.freeze(['whole', ...api.TURRET_PIECES]);

/** The turret that is the whole selection, or null: a piece is chosen for one turret at a time. */
export function turretOf(d: api.Design, ids: readonly number[]): number | null {
  if (ids.length !== 1) return null;
  const p = api.getPart(d, ids[0]!);
  return p && p.type === api.PART_TYPES.Turret ? p.id : null;
}

interface Held {
  readonly key: string;
  readonly piece: PieceChoice;
}
const held = new WeakMap<Selection, Held>();
/** The selections whose changes already drop their choice (one listener each, for as long as the selection lives). */
const watched = new WeakSet<Selection>();
const listeners = new Set<() => void>();
const keyOf = (ids: readonly number[]): string => ids.join(',');

/** Calls `fn` when a piece is chosen; answers what stops it. */
export function onPieceChoice(fn: () => void): () => void {
  listeners.add(fn);
  return () => void listeners.delete(fn);
}

/** The piece chosen for the selection as it is now: Whole unless this very selection had one chosen. */
export function pieceNow(selection: Selection): PieceChoice {
  const h = held.get(selection);
  return h && h.key === keyOf(selection.ids) ? h.piece : 'whole';
}

/**
 * Chooses `piece` for the selection as it is now. Any change of the selection afterward drops the choice at once, even one
 * that comes back to the same turret, so a turret picked again starts at Whole.
 */
export function choosePiece(selection: Selection, piece: PieceChoice): void {
  if (!watched.has(selection)) {
    watched.add(selection);
    selection.onChange(() => {
      const h = held.get(selection);
      if (h && h.key !== keyOf(selection.ids)) {
        held.delete(selection);
        for (const fn of [...listeners]) fn();
      }
    });
  }
  if (piece === 'whole') held.delete(selection);
  else held.set(selection, { key: keyOf(selection.ids), piece });
  for (const fn of [...listeners]) fn();
}

/** What a session on one piece carries to its commit (TransformStart.piece). */
export type PieceStart = NonNullable<TransformStart['piece']>;

/**
 * The point `piece` of turret `id` turns and scales about unless the header names another: its own pivot (core's
 * turretPiecePivots), else the turret's center the header's plan gave.
 */
export function pieceCenter(d: api.Design, id: number, piece: api.TurretPiece, fallback: api.Vec3): api.Vec3 {
  return api.turretPiecePivots(d, id)?.[piece] ?? fallback;
}

/**
 * The arguments of ViewPane.begin for a G, R, S or handle drag on `ok`: as the whole parts' plan gives them, or, with
 * one turret selected and a piece chosen, a session on that piece. The piece turns about its own point (pieceCenter)
 * while the header's Pivot is the default Median; Cursor and Active Element still apply as picked (Individual Origins
 * has nothing to do with one part).
 */
export function pieceBegin(
  mode: TransformMode,
  ok: readonly number[],
  plan: PivotPlan,
  drag: DragStart | undefined,
  d: api.Design,
  selection: Selection,
  kind: PivotKind = 'median',
): [TransformMode, readonly number[], api.Vec3, DragStart | undefined, boolean, Pick<TransformStart, 'each' | 'note' | 'piece'>] {
  const turret = turretOf(d, selection.ids);
  const piece = pieceNow(selection);
  const note = plan.note ? { note: plan.note } : {};
  if (turret === null || piece === 'whole' || ok.length !== 1 || ok[0] !== turret) return [mode, ok, plan.center, drag, false, { each: plan.each, ...note }];
  const center = kind === 'median' || kind === 'individual' ? pieceCenter(d, turret, piece, plan.center) : plan.center;
  return [mode, ok, center, drag, false, { ...note, piece: { id: turret, piece } }];
}

type PreviewScene = Pick<ShipScene, 'setPreview' | 'setStatePreview'>;
/** The turret alone in a design of its own, by the design it is dragged in: made once a drag. */
const alone = new WeakMap<api.Design, { id: number; design: api.Design }>();
function turretAlone(d: api.Design, id: number): api.Design | null {
  const was = alone.get(d);
  if (was?.id === id) return was.design;
  const part = api.getPart(d, id);
  if (!part) return null;
  // Through an edit of nothing, so that over Rust it is a design the module holds, and doesn't cross whole at each move.
  const design = api.applyEdits({ ...d, parts: [part] }, []).design;
  alone.set(d, { id, design });
  return design;
}

/** The turrets each scene draws a piece preview of now, each with the members of its set that move along. */
const drawn = new WeakMap<object, Map<number, readonly number[]>>();

/** The set members a drag of a piece brings with it, by the design it is dragged in: asked once a drag. */
const sides = new WeakMap<api.Design, { key: string; ids: readonly number[] }>();
/**
 * The parts moveTurretPiece moves along with `piece` of turret `id`: the gunner screen's side of its set with the screen,
 * the gunner's side with the gunner (core's turretSetSides), a mirrored console or screen in it included. None for the
 * base and the gun.
 */
export function movedAlong(d: api.Design, companion: api.Companion, id: number, piece: api.TurretPiece): readonly number[] {
  if (piece !== 'screen' && piece !== 'gunner') return [];
  const key = `${id} ${piece}`;
  const was = sides.get(d);
  if (was?.key === key) return was.ids;
  let ids: readonly number[] = [];
  try {
    ids = api.turretSetSides(d, id, companion)?.[piece] ?? [];
  } catch (err) {
    noAnswer("a turret's set", err);
  }
  sides.set(d, { key, ids });
  return ids;
}

/** The mirror across the ship's middle, and the parts of the other side that a scene draws moved. */
/** Made when it is asked for: the core isn't ready yet when the page loads this file. */
const overMiddle = (): ReturnType<typeof api.scaling> => api.scaling([-1, 1, 1]);
const sided = new WeakMap<PreviewScene, readonly number[]>();

/**
 * Draws a running session in the scene: whole parts moved by the session's matrix, or, for a piece, the turret as
 * moveTurretPiece would leave it (its piece moved, the rest as it was) in the turret's place, with the members of its set
 * that move along (movedAlong, by `companion`) moved whole. The edit runs on the turret part alone, so the cost doesn't
 * grow with the ship. A matrix core refuses (a scale of 0) keeps the last picture.
 */
export function showMoved(scene: PreviewScene, d: api.Design, s: TransformSession, companion: api.Companion = api.EMPTY_COMPANION): void {
  if (!s.piece) {
    const ids = s.previewIds;
    scene.setPreview(ids, s.each ? (id) => s.matrixOf(id) : s.matrix());
    // The other side of one that is on both sides of the ship goes along, as the step moves it (the core's both_sides.rs). One that is moved itself goes its own way.
    const across = new Map(ids.flatMap((id): [number, number][] => {
      const other = acrossOf(companion, id);
      return other === null || ids.includes(other) ? [] : [[other, id]];
    }));
    if (!across.size) return;
    sided.set(scene, [...across.keys()]);
    return scene.setPreview([...across.keys()], (other) => api.multiply(overMiddle(), api.multiply(s.matrixOf(across.get(other)!), overMiddle())) as api.Mat4);
  }
  const { id, piece } = s.piece;
  pastStates.look();
  const turret = turretAlone(d, id);
  if (!turret) return;
  let after: api.Design;
  try {
    after = api.applyEdits(turret, [api.moveTurretPiece(id, piece, s.matrix())]).design;
  } catch (err) {
    noAnswer("a turret piece's move", err);
    return;
  }
  try {
    const set = drawn.get(scene) ?? new Map<number, readonly number[]>();
    drawn.set(scene, set);
    const along = movedAlong(d, companion, id, piece);
    set.set(id, along);
    if (along.length) scene.setPreview(along, s.matrix());
    scene.setStatePreview(id, questions.drawPart({ design: after, companion: api.EMPTY_COMPANION }, id), 'piece');
  } finally {
    // One a move of the pointer. A move that leaves the turret as it was gives `turret` itself, which the next one needs.
    if (after !== turret) drop(after);
  }
}

/** Puts parts `ids` back as the design has them: no moved copy, no piece preview. */
export function dropMoved(scene: PreviewScene, ids: readonly number[]): void {
  scene.setPreview([...ids, ...(sided.get(scene) ?? [])], null);
  sided.delete(scene);
  const set = drawn.get(scene);
  if (!set) return;
  for (const id of ids) {
    const along = set.get(id);
    if (!set.delete(id)) continue;
    if (along?.length) scene.setPreview(along, null);
    scene.setStatePreview(id, null, 'piece');
  }
}
