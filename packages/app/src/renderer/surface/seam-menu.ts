// SPDX-License-Identifier: MIT
// Ctrl+E in edit mode, and Seams in the UV editor: the Seams menu (Surface B Task 5, design 2026-12-14 §5.2). Mark Seam and
// Clear Seam on the picked edges (core's markSeams: a pending mark the next unwrap cuts at, or a cleared one it joins
// across), Seams from Angle on the picked faces (every edge between them sharper than the typed degrees, 30 by default,
// Blender's default), and Seams from Islands (design §5.2: the pending marks on the picked faces cleared, core's
// clearPendingSeams, so the islands are the UVs' own again). A loop is marked by picking it first (Alt+click, select.loop) and then Mark Seam,
// as in Blender. No UV moves: each is one step on the companion's seam marks.
//
// Prior art: Blender's Edge menu (Ctrl+E) in edit mode: Mark Seam, Clear Seam; its UV › Seams from Islands; Smart UV
// Project's angle limit. Faces level takes faces mode once (ledger ruling), so 2 (edges) works here for seams.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { MenuChoice } from '../model/edit-menus';
import { FloatingMenu } from '../view/floating-menu';
import type { StatusFn } from '../status-message';
import { commitEditsOrReport } from '../workspaces';
import type { ActionRegistry } from '../actions/registry';
import { linkedEdits } from './linked-paint';

export type SeamId = 'mark' | 'clear' | 'angle' | 'islands';

/** Seams from Angle's starting degrees: Blender's 30. */
export const SEAM_ANGLE_DEG = 30;

/** The Seams menu's entries: Mark and Clear need picked edges; Angle and Islands need faces. */
export function seamChoices(o: { edges: number; faces: number }): MenuChoice<SeamId>[] {
  const t = TEXT.surface.uv.seams;
  const entry = (id: SeamId, label: string, why: string | null): MenuChoice<SeamId> => ({ id, label, ...(why ? { enabled: false, why } : { enabled: true }) });
  return [
    entry('mark', t.mark, o.edges > 0 ? null : t.needEdges),
    entry('clear', t.clear, o.edges > 0 ? null : t.needEdges),
    { ...entry('angle', t.fromAngle, o.faces > 0 ? null : t.needFaces), separator: true, field: { value: String(SEAM_ANGLE_DEG), tip: t.angleTip } },
    { ...entry('islands', t.fromIslands, o.faces > 0 ? null : t.needFaces), ...(o.faces > 0 ? { why: t.fromIslandsTip } : {}) },
  ];
}

/** What a Seams entry works on: edit mode's part (its state as shown), its picked edges by their ends, and the picked faces. */
export interface SeamTarget {
  part: number | null;
  state?: number;
  edges: readonly (readonly [api.Vec3, api.Vec3])[];
  faces: readonly api.UvSelection[];
}

/**
 * The edits entry `id` makes on `t`, or the reason it makes none: Mark and Clear one markSeams on the picked edges;
 * Angle one seamsFromAngle at `deg`; Islands one clearPendingSeams on the picked faces.
 */
export function seamEdits(id: SeamId, t: SeamTarget, o: { design: api.Design; companion: api.Companion; deg?: number }): api.Edit[] | string {
  const s = TEXT.surface.uv.seams;
  if (id === 'mark' || id === 'clear') {
    if (t.part === null || !t.edges.length) return s.needEdges;
    return [api.markSeams({ part: t.part, ...(t.state === undefined ? {} : { state: t.state }), edges: t.edges.map((e) => [e[0], e[1]] as const) }, id === 'mark')];
  }
  if (!t.faces.length) return s.needFaces;
  if (id === 'angle') {
    const deg = o.deg ?? SEAM_ANGLE_DEG;
    if (!(Number.isFinite(deg) && deg > 0 && deg < 180)) return s.badAngle;
    return [api.seamsFromAngle(t.faces, deg)];
  }
  // Islands (design 2026-12-14 §5.2): the pending marks on the picked faces cleared, so the islands are the UVs' own.
  return [api.clearPendingSeams(t.faces)];
}

/**
 * What the Seams menu acts on now: edit mode's part (in the state the view shows), its picked edges by their ends, and
 * the picked faces (else the whole part). With live symmetry on, edit mode takes a pick on the far half as its mirror on
 * the kept half (EditSelection's mirror, Blender's X-Mirror), so Mark Seam stores that kept-half edge: the far half is
 * the kept half's mirror, rebuilt from it.
 */
export function seamTarget(o: {
  on: boolean;
  part: number | null;
  selection: { elementsAs(mode: 'edges'): api.MeshElements | null; storedEdges?(): { a: api.Vec3; b: api.Vec3 }[] } | null;
  design: api.Design;
  faces: readonly api.UvSelection[];
}): SeamTarget {
  const part = o.on ? o.part : null;
  const own = o.selection?.storedEdges?.();
  const els = part === null ? null : own ? (own.length ? { edges: own } : null) : o.selection?.elementsAs('edges');
  const edges = els && 'edges' in els && Array.isArray(els.edges) ? (els.edges as readonly { a: api.Vec3; b: api.Vec3 }[]).map((x) => [x.a, x.b] as const) : [];
  const shown = part !== null ? api.storedStates(o.design, part)?.current : undefined;
  const st = shown === undefined ? {} : { state: shown };
  return { part, ...st, edges, faces: o.faces.length ? o.faces : part !== null ? [{ part, ...st }] : [] };
}

export interface SeamMenuDeps {
  host(): { readonly design: api.Design; readonly companion: api.Companion; edit(label: string, edits: readonly api.Edit[]): Promise<api.ChangeEvent | null> };
  status: StatusFn;
  /** Edit mode's part and picked edges, and the picked faces, now. */
  target(): SeamTarget;
  show?(parent: HTMLElement, px: readonly [number, number], title: string, choices: readonly MenuChoice<SeamId>[], pick: (c: MenuChoice<SeamId>, typed?: string) => void): void;
}

export class SeamMenu {
  private readonly menu = new FloatingMenu();

  constructor(private readonly d: SeamMenuDeps) {}

  /** Opens the menu at `px` in `parent`. */
  open(parent: HTMLElement, px: readonly [number, number]): void {
    const t = this.d.target();
    const choices = seamChoices({ edges: t.edges.length, faces: t.faces.length });
    const pick = (c: MenuChoice<SeamId>, typed?: string): void => void this.run(c.id, typed);
    if (this.d.show) this.d.show(parent, px, TEXT.surface.uv.seams.title, choices, pick);
    else this.menu.show(parent, px, TEXT.surface.uv.seams.title, choices, pick);
  }

  /** Runs entry `id` (Angle with its typed degrees) as one step. True when the step was made. */
  async run(id: SeamId, typed?: string): Promise<boolean> {
    const h = this.d.host();
    const deg = typed === undefined || typed.trim() === '' ? SEAM_ANGLE_DEG : Number(typed.replace(/°/g, '').trim());
    let edits: api.Edit[] | string;
    try {
      edits = seamEdits(id, this.d.target(), { design: h.design, companion: h.companion, deg });
    } catch (err) {
      this.d.status(err instanceof Error ? err.message : String(err), 'problem');
      return false;
    }
    if (typeof edits === 'string') {
      this.d.status(edits, 'problem');
      return false;
    }
    const s = TEXT.surface.uv.seams.steps;
    const label = id === 'mark' ? s.mark : id === 'clear' ? s.clear : id === 'angle' ? s.angle(String(deg)) : s.islands;
    return (await commitEditsOrReport(h as never, label, linkedEdits(h, edits), this.d.status)) === null;
  }

  close(): void {
    this.menu.close();
  }
}

/**
 * Registers mesh.seamMenu (Ctrl+E in edit mode) on `r`: it opens the menu at the press;
 * out of edit mode it is greyed with why. The answer takes it out again.
 */
export function registerSeamMenu(r: ActionRegistry, o: { editing(): boolean; open(at?: readonly [number, number]): void }): () => void {
  return r.register('mesh.seamMenu', { available: () => (o.editing() ? true : TEXT.surface.uv.seams.needEdges), run: (at) => o.open(at) });
}
