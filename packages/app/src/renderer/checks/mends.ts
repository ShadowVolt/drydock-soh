// SPDX-License-Identifier: MIT
// What Drydock can mend of a cause by itself, and doing it: a repair of core's (api.repair), the edits the interior's problems come
// with, or Fit to hull volume. One place or all of them, always one undo step. A place core refuses is left out of the step and
// said, so that one stubborn room doesn't hold up the others.
import * as api from '@drydock-soh/core/api';
import type { InteriorProblem, RoomId, RoomListRow } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import { adoptions, commitRooms, type RoomsDeps } from '../interior/room-edits';
import type { StatusFn } from '../status-message';
import { tieEdit, tieOf } from '../view/belongs-row';
import { commitEditsOrReport, reportRefusal, type WorkspaceContext } from '../workspaces';
import type { ProblemRow } from './problem-list';

/** A way to mend a problem. */
export interface Remedy {
  /** The repair's id, or the edit's name. */
  readonly by: string;
  /** What it does: its line in the list, and the undo step's name. */
  readonly word: string;
}

/** The cause Systems mends with a button of its own. */
const FIT = 'fitVolumes';

/** The panel with no station, which one click ties where the ship has one station for it. */
const TIE = 'tie';
const UNTIED = 'service-panel-unassociated';

const isRepair = (by: string): boolean => Object.hasOwn(api.REPAIRS, by);

/** The remedies of `p`; `interior` has the interior's problems by their keys, `design` is the one the problem is of. */
export function remediesOf(p: ProblemRow, interior: ReadonlyMap<string, InteriorProblem>, design?: api.Design): readonly Remedy[] {
  const { id, repair, parts } = p.problem;
  if (id === UNTIED) return design && tieOf(design, parts[0]!)?.fits.length === 1 ? [{ by: TIE, word: TEXT.launch.tie }] : [];
  if (id === 'volumes-over-hull') return [{ by: FIT, word: TEXT.systems.fit }];
  if (repair !== undefined && isRepair(repair)) return [{ by: repair, word: TEXT.launch.mend[repair] ?? api.REPAIRS[repair]!.label }];
  const words: Readonly<Record<string, string>> = TEXT.interior.problems.mend;
  return (interior.get(p.key)?.mend ?? []).flatMap(({ by }) => (words[by] === undefined ? [] : [{ by, word: words[by] }]));
}

/** Whether the ways to mend `p` have to be asked of the document worker. */
export const asksInterior = (p: ProblemRow): boolean => p.problem.repair !== undefined && !isRepair(p.problem.repair);

/** One line of a cause's remedies: what it does and the places it can do it at, by their numbers in the cause. */
export interface CauseRemedy extends Remedy {
  readonly at: readonly number[];
}

export function causeRemedies(problems: readonly ProblemRow[], interior: ReadonlyMap<string, InteriorProblem>, design?: api.Design): readonly CauseRemedy[] {
  const out = new Map<string, Remedy & { at: number[] }>();
  problems.forEach((p, i) => {
    for (const r of remediesOf(p, interior, design)) {
      const had = out.get(r.by);
      if (had) had.at.push(i);
      else out.set(r.by, { ...r, at: [i] });
    }
  });
  return [...out.values()];
}

/** The interior's problems by problemKey. */
export function interiorByKey(problems: readonly InteriorProblem[]): ReadonlyMap<string, InteriorProblem> {
  return new Map(problems.map((p) => [api.problemKey(p.problem), p]));
}

type Host = WorkspaceContext['session']['host'];

/** Those of `edits` core takes one after the other behind `front`, and how many it doesn't. Nothing is changed by asking. */
export async function taken(host: Pick<Host, 'preview'>, front: readonly api.Edit[], edits: readonly api.Edit[]): Promise<{ kept: readonly api.Edit[]; left: number; why: string }> {
  const kept = [...edits];
  let why = '';
  // One alone is tried by the step itself, which says why not.
  while (kept.length > 1) {
    const a = await host.preview([...front, ...kept]);
    if (a.ok || !('refused' in a) || a.index === undefined || a.index < front.length || a.index - front.length >= kept.length) break;
    why = a.refused;
    kept.splice(a.index - front.length, 1);
  }
  return { kept, left: edits.length - kept.length, why };
}

/** Mends `problems` with `r` in one undo step, saying what it couldn't. Never rejects. */
export async function mend(ctx: Pick<WorkspaceContext, 'session' | 'status'>, r: Remedy, problems: readonly ProblemRow[]): Promise<void> {
  const { host } = ctx.session;
  const { mark } = host;
  const moved = (): boolean => {
    if (ctx.session.host === host && host.mark === mark) return false;
    ctx.status(TEXT.interior.movedOn, 'warning');
    return true;
  };
  try {
    let step: { kept: readonly api.Edit[]; left: number; why: string };
    let made: boolean;
    if (r.by === FIT || r.by === TIE || isRepair(r.by)) {
      const tie = (p: ProblemRow): api.Edit[] => {
        const id = p.problem.parts[0]!;
        const to = tieOf(host.design, id)?.fits;
        return to?.length === 1 ? [tieEdit(host.design, id, to[0]!)] : [];
      };
      const edits = r.by === FIT ? [api.fitVolumes()] : r.by === TIE ? problems.flatMap(tie) : problems.map((p) => api.repair(r.by, bare(p.problem)));
      if (!edits.length) return;
      step = await taken(host, [], edits);
      if (moved()) return;
      // Core says why in its own words: those are the tip behind ours.
      const plain: StatusFn = (text, kind, title) => (kind === 'problem' ? ctx.status(TEXT.launch.cantMend, 'problem', text) : ctx.status(text, kind, title));
      made = (await commitEditsOrReport(host, r.word, () => api.handEdits(step.kept, host.companion), plain)) === null;
    } else {
      // Asked anew: the edits hold for the design as it is now.
      const a = await host.interior<'rooms'>({ kind: 'rooms' });
      if (moved()) return;
      if (!a.ok) {
        if ('refused' in a) ctx.status(a.refused, 'problem');
        return;
      }
      const now = interiorByKey(a.found.problems);
      const theirs = problems.flatMap((p) => now.get(p.key) ?? []);
      const rooms: RoomId[] = [...new Set(theirs.flatMap((p) => p.rooms))];
      // Several problems of one room can have the same way out.
      const edits = new Map(theirs.flatMap((p) => p.mend.filter((m) => m.by === r.by).flatMap((m) => m.edits)).map((e) => [JSON.stringify(e), e]));
      if (!edits.size) return;
      const row = (id: RoomId): RoomListRow | null => a.found.rooms.find((x) => x.id === id) ?? null;
      const d: RoomsDeps = { ctx, host: () => ctx.session.host, state: { row } };
      step = await taken(host, adoptions(d, rooms), [...edits.values()]);
      if (moved()) return;
      made = await commitRooms(d, r.word, rooms, step.kept);
    }
    if (made && step.left) ctx.status(TEXT.launch.notAll(step.left), 'warning', step.why);
  } catch (e) {
    reportRefusal(e, ctx.status);
  }
}

/** The problem as the check gave it, without the words the app adds. */
function bare(p: api.Problem & { readonly said?: unknown }): api.Problem {
  const { said: _, ...own } = p;
  return own;
}
