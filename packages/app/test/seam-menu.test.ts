// SPDX-License-Identifier: MIT
// Ctrl+E's Seams menu on the Surface tab (Surface B Task 5): Mark and Clear on the picked edges, Seams from Angle with
// its degrees, Seams from Islands on the UVs' breaks; one step each.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { KEYMAP, actionFor } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { SEAM_ANGLE_DEG, seamChoices, SeamMenu, seamTarget, type SeamTarget } from '../src/renderer/surface/seam-menu';
import { EditSelection, topologyOf } from '../src/renderer/model/edit-selection';
import { mirrorPick } from '../src/renderer/model/symmetry-switch';
import { rigDesign } from './helpers/uv-rig';
import { opOf, steppedHost } from './helpers/uv-menus';

function rig(t: Partial<SeamTarget> = {}) {
  const r = rigDesign();
  const host = steppedHost(r.d);
  // Edges 0-1 of part A's first face, by their ends, as edit mode's pick gives them (elementsAs('edges')).
  const f0 = api.facesOf(r.d, r.a)[0]!.tris[0]!;
  const edge = [f0[0]!.pos, f0[1]!.pos] as const;
  const said: string[] = [];
  const shown: { title: string; ids: string[]; field?: string }[] = [];
  const target: SeamTarget = { part: r.a, edges: [edge], faces: [{ part: r.a, faces: [0, 1, 2, 3] }], ...t };
  const menu = new SeamMenu({
    host: () => host,
    status: (s) => void said.push(s),
    target: () => target,
    show: (_p, _px, title, choices) => void shown.push({ title, ids: choices.map((c) => c.id), ...(choices.find((c) => c.field) ? { field: choices.find((c) => c.field)!.field!.value } : {}) }),
  });
  return { ...r, host, menu, said, shown, edge };
}

describe('the Seams menu', () => {
  it('Ctrl+E Mark Seam sends one markSeams with the picked edges', async () => {
    const r = rig();
    // Ctrl+E in edit mode is the menu's action; the page registers it, and it opens the menu.
    const actions = new ActionRegistry({ status: () => undefined, busy: () => false });
    actions.register('mesh.seamMenu', { run: () => r.menu.open({} as never, [4, 4]) });
    const a = actionFor({ code: 'KeyE', ctrl: true, shift: false, alt: false }, ['edit', 'window'], KEYMAP)!;
    expect(a).toBe('mesh.seamMenu');
    actions.run(a, 'edit');
    expect(r.shown).toHaveLength(1);
    expect(r.shown[0]!.title).toBe(TEXT.surface.uv.seams.title);
    expect(r.shown[0]!.ids).toEqual(['mark', 'clear', 'angle', 'islands']);
    // Mark Seam: one step, one markSeams on edit mode's part with the picked edge's ends, marked on.
    expect(await r.menu.run('mark')).toBe(true);
    expect(r.host.sent).toHaveLength(1);
    expect(r.host.sent[0]!.label).toBe(TEXT.surface.uv.seams.steps.mark);
    expect(r.host.sent[0]!.edits).toHaveLength(1);
    const e = opOf(r.host.sent[0]!.edits[0]!);
    expect(e.op).toBe('markSeams');
    expect(e.args[0]).toEqual({ part: r.a, edges: [[r.edge[0], r.edge[1]]] });
    expect(e.args[1]).toBe(true);
    // The mark reached the companion: seamEdges reads it as marked.
    expect(api.seamEdges(r.host.design, r.host.companion, [{ part: r.a }]).some((x) => x.kind === 'marked')).toBe(true);
    // Clear Seam: the same edges, off.
    await r.menu.run('clear');
    expect(opOf(r.host.sent[1]!.edits[0]!).args[1]).toBe(false);
    // With no edge picked Mark and Clear are greyed and say why.
    const none = seamChoices({ edges: 0, faces: 2 });
    expect(none.filter((c) => !c.enabled).map((c) => [c.id, c.why])).toEqual([['mark', TEXT.surface.uv.seams.needEdges], ['clear', TEXT.surface.uv.seams.needEdges]]);
  });

  it('Seams from Angle sends seamsFromAngle with its degrees', async () => {
    const r = rig();
    r.menu.open({} as never, [4, 4]);
    // 30 by default, in the entry's field.
    expect(r.shown[0]!.field).toBe(String(SEAM_ANGLE_DEG));
    expect(SEAM_ANGLE_DEG).toBe(30);
    expect(await r.menu.run('angle')).toBe(true);
    const e = opOf(r.host.sent[0]!.edits[0]!);
    expect(e.op).toBe('seamsFromAngle');
    expect(e.args).toEqual([[{ part: r.a, faces: [0, 1, 2, 3] }], 30]);
    // A typed angle goes as typed; a bad one changes nothing and says why.
    expect(await r.menu.run('angle', '45°')).toBe(true);
    expect(opOf(r.host.sent[1]!.edits[0]!).args[1]).toBe(45);
    expect(await r.menu.run('angle', 'steep')).toBe(false);
    expect(r.said.at(-1)).toBe(TEXT.surface.uv.seams.badAngle);
    expect(r.host.sent).toHaveLength(2);
  });

  it('Seams from Islands sends clearPendingSeams on the picked faces', async () => {
    // Two faces laid as one island, a seam marked between them: the next unwrap would cut there. Seams from Islands
    // clears it (design §5.2), so the islands are the UVs' own again; one step, no UV moved.
    let d = api.newDesign('spacecraft', 'Strip');
    const vs: [number, number, number][] = [[0, 0, 0], [1, 0, 0], [2, 0, 0], [0, 1, 0], [1, 1, 0], [2, 1, 0]];
    d = api.applyEdit(d, api.addPartOfType('Mesh', { faces: api.mesh(vs, [[0, 1, 4, 3], [1, 2, 5, 4]]) })).design;
    const id = d.parts.at(-1)!.id;
    d = api.applyEdit(d, api.unwrap([{ part: id }], { method: 'facing', sizeFt: 2 })).design;
    const host = steppedHost(d);
    await host.edit('Mark', [api.markSeams({ part: id, edges: [[[1, 0, 0], [1, 1, 0]]] }, true)]);
    expect(api.uvIslands(host.design, host.companion, [{ part: id }])).toHaveLength(2);
    const faces = [{ part: id, faces: [0, 1] }];
    const m = new SeamMenu({ host: () => host, status: () => undefined, target: () => ({ part: id, edges: [], faces }) });
    const uvs = JSON.stringify(api.facesOf(host.design, id).map((f) => f.tris.flat().map((v) => v.uv)));
    expect(await m.run('islands')).toBe(true);
    expect(host.sent).toHaveLength(2);
    expect(host.sent[1]!.label).toBe(TEXT.surface.uv.seams.steps.islands);
    expect(host.sent[1]!.edits.map(opOf)).toEqual([{ op: 'clearPendingSeams', args: [faces] }]);
    expect(api.uvIslands(host.design, host.companion, [{ part: id }])).toHaveLength(1);
    expect(JSON.stringify(api.facesOf(host.design, id).map((f) => f.tris.flat().map((v) => v.uv)))).toBe(uvs);
    // Its tooltip says what it does.
    expect(seamChoices({ edges: 0, faces: 2 }).find((c) => c.id === 'islands')!.why).toBe(TEXT.surface.uv.seams.fromIslandsTip);
  });

  it('under live symmetry, Mark Seam on a far-half edge stores its kept-half mirror (review M6)', async () => {
    // A strip of four unit faces from x = -2 to 2, live symmetry on x = 0 keeping +x. The edge at x = -1 is picked on
    // the far half: edit mode takes it as its mirror at x = 1 (Blender's X-Mirror), and that is the edge stored.
    const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
    const faces = api.mesh([0, 1].flatMap((y) => [-2, -1, 0, 1, 2].map((x) => [x, y, 0] as api.Vec3)), [[0, 1, 6, 5], [1, 2, 7, 6], [2, 3, 8, 7], [3, 4, 9, 8]]) as api.Face[];
    const d = api.applyEdit(api.newDesign('spacecraft', 'Sym'), api.addPartOfType('Mesh', { faces })).design;
    const id = d.parts.at(-1)!.id;
    const sel = new EditSelection(id, topologyOf(api.facesOf(d, id)), 'edges');
    const t = sel.topology;
    sel.setMirror((mode, i) => mirrorPick(t, mode, i, sym));
    const edgeAt = (x: number): number => t.edges.findIndex((e) => e.every((q) => Math.abs(t.points[q]![0] - x) < 1e-9));
    sel.click(edgeAt(-1), false);
    const target = seamTarget({ on: true, part: id, selection: sel, design: d, faces: [] });
    expect(target.edges).toHaveLength(1);
    expect(target.edges[0]!.map((p) => p[0])).toEqual([1, 1]);
    const host = steppedHost(d);
    const m = new SeamMenu({ host: () => host, status: () => undefined, target: () => target });
    expect(await m.run('mark')).toBe(true);
    const stored = (host.companion.surface?.seams ?? []).map((x) => [...(x as unknown as { a: number[] }).a, ...(x as unknown as { b: number[] }).b]);
    expect(stored).toHaveLength(1);
    expect(stored[0]!.filter((_, k) => k % 3 === 0)).toEqual([1, 1]);
    // With no face picked, the angle and islands entries take the whole part.
    expect(target.faces).toEqual([{ part: id }]);
  });
});
