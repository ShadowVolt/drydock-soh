// SPDX-License-Identifier: MIT
// Belongs to: the part the picked one is tied to, by its user's name, the parts it can belong to, and a click on one of the
// stations in the view. It shows in the item panel and in Interior's People while one such part is picked, and each choice is one
// undo step. A service panel, a berth name and a life support display are chosen here; a barrier, a walked space or a crew path
// that is tied to a door or to the gear shows here too, to be untied. Who can belong to whom is the game's Associate
// (AuDesign::PartsAssociate) narrowed to what the game reads the tie for.
import './belongs-row.css';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { el } from '../systems/dom';
import { reportRefusal, type WorkspaceContext } from '../workspaces';
import { partHit } from './landing';
import { rowLabel } from './picking';
import { partRows, rowOf } from './part-rows';

const P = api.PART_TYPES;
const BERTHS = [P.BerthCapt, P.BerthCrew, P.BerthOfficer, P.BerthPassenger, P.BerthTroop] as const;
/** The part types each tie is chosen among, by the tied part's type. */
const CHOSEN: ReadonlyMap<number, readonly number[]> = new Map<number, readonly number[]>([
  [P.PanelFTLDrive, [P.StationEngineer, P.ConsoleEngineer]],
  [P.PanelWeapon, [P.StationFireControl, P.ConsoleFireControl]],
  [P.StatusLifeSupport, [P.RoomVoid]],
  [P.BerthName, BERTHS],
]);
/** Tied to a door or to the gear, which their own panels do: here they are only let go. */
const LET_GO: ReadonlySet<number> = new Set([P.Barrier, P.RoomVoid, P.HullVoid, P.EnvironmentVoid, P.PathWalk, P.PathLadder]);

export interface Tie {
  readonly type: number;
  /** What it belongs to now, 0 for nothing. It may be a part that is gone. */
  readonly now: number;
  /** What it can belong to. */
  readonly fits: readonly number[];
}

/** Part `id`'s tie; null for a part that has none to show. */
export function tieOf(d: api.Design, id: number): Tie | null {
  const type = rowOf(d, id)?.type ?? -1;
  const among = CHOSEN.get(type);
  if (!among && !LET_GO.has(type)) return null;
  const part = api.getPart(d, id);
  // A part an old version saved has no place for a tie.
  const now = part ? api.readSettings(part).assoc_part : undefined;
  if (typeof now !== 'number' || (!among && now === 0)) return null;
  let fits = partRows(d).filter((r) => among?.includes(r.type) && r.id !== id).map((r) => r.id);
  // An FTL drive's panel serves a station with a drive, where any has one. Core ties a new panel by the same rule (uses.rs).
  if (type === P.PanelFTLDrive) {
    const driving = fits.filter((s) => (api.partModule(d, s)?.module ?? 0) !== 0);
    if (driving.length) fits = driving;
  }
  return { type, now, fits };
}

/** The edit that ties `id` to `to`, or lets it go with 0, which takes the state of a door or the gear with it. */
export function tieEdit(d: api.Design, id: number, to: number): api.Edit {
  const part = api.getPart(d, id);
  const stated = to === 0 && part !== null && 'assoc_state' in api.readSettings(part);
  return api.setPartSettings(id, stated ? { assoc_part: 0, assoc_state: 0 } : { assoc_part: to });
}

export class BelongsRow {
  readonly element = el('section', 'module-row belongs-row');
  private readonly name = el('p', 'part-name');
  private readonly select = el('select', 'belongs');
  private readonly pick = el('button', 'belongs-pick', TEXT.belongs.pick);
  private readonly line = el('p', 'part-line');
  private id: number | null = null;
  private waiting = false;

  constructor(private readonly ctx: WorkspaceContext) {
    this.element.hidden = true;
    this.select.setAttribute('aria-label', TEXT.belongs.head);
    this.select.dataset.belongs = '';
    this.select.addEventListener('change', () => void this.tie(Number(this.select.value)));
    this.pick.type = 'button';
    this.pick.addEventListener('click', () => this.pickInView());
    this.element.append(el('h4', '', TEXT.belongs.head), this.name, this.select, this.pick, this.line);
  }

  dispose(): void {
    this.stopWaiting();
    this.element.remove();
  }

  /** Shows the row for the selected parts `ids`: one part with a tie, else nothing. */
  show(ids: readonly number[]): void {
    const { design, companion } = this.ctx.session.host;
    const id = ids.length === 1 ? ids[0]! : null;
    if (id !== this.id) this.stopWaiting();
    this.id = id;
    const tie = id === null ? null : tieOf(design, id);
    this.element.hidden = tie === null;
    if (id === null || !tie) return;
    const t = TEXT.belongs;
    const label = (part: number): string => {
      const row = rowOf(design, part);
      return row ? rowLabel(row, companion) : t.gone;
    };
    this.name.textContent = label(id);
    const offered = tie.now !== 0 && !tie.fits.includes(tie.now) ? [tie.now, ...tie.fits] : tie.fits;
    const option = (value: number, words: string): HTMLOptionElement => {
      const o = el('option', '', words);
      o.value = String(value);
      return o;
    };
    this.select.replaceChildren(option(0, t.nothing), ...offered.map((p) => option(p, label(p))));
    this.select.value = String(tie.now);
    // Only the stations stand in the view to be clicked: rooms and berths are the game's side.
    const stations = tie.type === P.PanelFTLDrive || tie.type === P.PanelWeapon;
    this.pick.hidden = !stations || tie.fits.length === 0;
    this.line.textContent = stations && tie.fits.length === 0 ? (tie.type === P.PanelWeapon ? t.noFireControl : t.noEngineer) : '';
  }

  private stopWaiting(): void {
    if (this.waiting) this.ctx.view.clickOff();
    this.waiting = false;
  }

  private pickInView(): void {
    const id = this.id;
    if (id === null) return;
    const host = this.ctx.session.host;
    this.waiting = true;
    this.ctx.view.clickOnce(TEXT.belongs.prompt, (px) => {
      this.waiting = false;
      if (host !== this.ctx.session.host || id !== this.id) return;
      const { view, status } = this.ctx;
      const to = partHit(view.scene, view.viewport.ray(px), view.shown.snapSkip())?.part;
      if (to === undefined || !tieOf(host.design, id)?.fits.includes(to)) return status(TEXT.belongs.notOne, 'warning');
      status('');
      void this.tie(to);
    });
  }

  private async tie(to: number): Promise<void> {
    const id = this.id;
    const host = this.ctx.session.host;
    const tie = id === null ? null : tieOf(host.design, id);
    if (id === null || !tie || tie.now === to) return;
    try {
      await host.edit(to === 0 ? TEXT.belongs.untieStep : TEXT.belongs.tieStep, api.handEdits([tieEdit(host.design, id, to)], host.companion));
    } catch (err) {
      reportRefusal(err, this.ctx.status);
      this.show([id]);
    }
  }
}
