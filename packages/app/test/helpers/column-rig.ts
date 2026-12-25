// SPDX-License-Identifier: MIT
// Edit mode as the right column sees it, over the real core: one part open with a pick on it, its steps made as edit mode makes them, and what they were kept in turn. No
// view is there: `lines` is how many lines the column draws over the ship. The caller installs the DOM (helpers/fake-dom.ts) before it opens one.
import * as api from '@drydock-soh/core/api';
import * as THREE from 'three';
import { ActionRegistry } from '../../src/renderer/actions/registry';
import { BodyState } from '../../src/renderer/model/body/body-state';
import { registerEditActions } from '../../src/renderer/model/edit-actions';
import type { MenuChoice } from '../../src/renderer/model/edit-menus';
import { EditSelection, topologyOfPart, type ElementMode } from '../../src/renderer/model/edit-selection';
import { Selection } from '../../src/renderer/view/picking';
import { commitEditsOrReport, type WorkspaceContext } from '../../src/renderer/workspaces';
import type { Topology } from '../../src/shared/packed-topology';
import type { FakeEl } from './fake-dom';
import { loopHost, settle } from './loop-host';

const none = (): (() => void) => () => undefined;

export async function columnRig(o: { readonly edits: readonly api.Edit[]; readonly mode?: ElementMode; readonly units?: 'm' | 'ft' }) {
  const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
  await host.edit('ship', [...o.edits]);
  await settle();
  const part = host.design.parts.at(-1)!.id;
  const said: (readonly [string, string | undefined])[] = [];
  const sent: { readonly label: string; readonly edits: readonly api.Edit[] }[] = [];
  const asked: { readonly title: string; readonly choices: readonly MenuChoice[]; pick(id: string): void }[] = [];
  const status = (text: string, kind?: string): void => void said.push([text, kind]);

  const body = new BodyState({ host: () => host });
  body.follow(part);
  const topology = (): Topology => body.topology ?? topologyOfPart(host.design, part, api.shownFaces(host.design, part)!.faces);
  const selection = new EditSelection(part, topology(), o.mode ?? 'edges');
  const edit = {
    on: true, onEnds: false, part, body, selection, onChange: none, userActed: () => undefined, mirror: () => undefined,
    live: () => host.companion.symmetry, links: () => host.companion.links,
    choose: (title: string, choices: readonly MenuChoice[], pick: (c: MenuChoice) => void) => void asked.push({ title, choices, pick: (id) => pick(choices.find((c) => c.id === id)!) }),
    stepWithPickBack: async (_s: EditSelection, label: string, edits: () => api.Edit[], moves: readonly { from: api.Vec3; to: api.Vec3 }[], say: never, notes: never): Promise<void> => {
      const made = edits();
      sent.push({ label, edits: made });
      const near = (a: readonly number[], b: readonly number[]): boolean => a.every((v, k) => Math.abs(v - b[k]!) < 1e-6);
      await commitEditsOrReport(host, body.step(label), () => body.commits(made), say, notes);
      body.follow(part);
      selection.carryTo(topology(), (p) => moves.find((m) => near(m.from, p))?.to ?? p);
    },
  };
  const actions = new ActionRegistry({ status, busy: () => false });
  registerEditActions(actions, edit as never, { extrude: () => undefined, status, host: () => host });
  const overlays = new THREE.Group();
  const picked = new Selection();
  const ctx = {
    session: { host, onState: none }, selection: picked, units: () => o.units ?? 'm', status, actions,
    view: { edit, onUnits: none, steps: { onCaughtUp: none }, scene: { overlays }, viewport: { invalidate: () => undefined }, shown: { watchLeft: () => () => null } },
  } as unknown as WorkspaceContext;

  /** Picks the elements of a kind whose middle `is` says yes to. */
  const pick = async (mode: ElementMode, is: (middle: api.Vec3) => boolean): Promise<number> => {
    selection.setMode(mode);
    const t = selection.topology;
    const of = mode === 'points' ? t.points.map((_, i) => [i]) : mode === 'edges' ? t.edges : t.faces;
    const found = of.flatMap((ids, i) => (is([0, 1, 2].map((k) => ids.reduce((s, p) => s + t.points[p]![k]!, 0) / ids.length) as unknown as api.Vec3) ? [i] : []));
    selection.setMany(found, 'replace');
    await settle();
    return found.length;
  };
  /** Types in a field and leaves it. */
  const type = async (input: FakeEl, text: string): Promise<void> => {
    input.value = text;
    input.fire('input');
    input.fire('change');
    await settle();
  };
  /** The part's own box, so that the mesh is asked and not the record. */
  const box = (id = part): { min: number[]; max: number[] } => {
    const all = api.facesOf(host.design, id).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos)));
    return { min: [0, 1, 2].map((k) => Math.min(...all.map((p) => p[k]!))), max: [0, 1, 2].map((k) => Math.max(...all.map((p) => p[k]!))) };
  };
  return { host, part, ctx, edit, body, selection, actions, said, sent, asked, pick, type, box, lines: () => overlays.children.length };
}
export type ColumnRig = Awaited<ReturnType<typeof columnRig>>;
