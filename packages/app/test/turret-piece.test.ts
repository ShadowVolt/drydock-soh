// SPDX-License-Identifier: MIT
// Turret pieces by hand (Systems S2 Task 3): with one turret selected, the Piece choice sends G, R, S and the handles to
// one piece through api.moveTurretPiece, one undo step for a drag; Whole is S1's move. The choice goes back to Whole
// when the selection changes. Every design here is built by its test.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { FEET_PER_METER } from '../src/renderer/core-root';
import { Selection } from '../src/renderer/view/picking';
import { PieceRow } from '../src/renderer/view/piece-row';
import { commitOrReport } from '../src/renderer/workspaces';
import { LandingKeys } from '../src/renderer/view/landing-keys';
import { ViewPane } from '../src/renderer/view/view-pane';
import { KEYMAP } from '../src/shared/keys';
import { TransformSession, commitTransform, pieceBegin, transformEdits, type TransformStart } from '../src/renderer/view/transform';
import { choosePiece, dropMoved, onPieceChoice, pieceNow, PIECE_CHOICES, showMoved, turretOf } from '../src/renderer/view/turret-piece';
import type { DocumentHost } from '../src/renderer/worker-host';
import { TEXT } from '../src/shared/text';
import type { DrawArrays } from '@drydock-soh/core-rs';
import { questions } from '../src/shared/questions';

/** What draws part `id` of `d`. */
const drawnOf = (d: api.Design, id: number): DrawArrays => questions.drawPart({ design: d, companion: api.EMPTY_COMPANION }, id)!;
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { loopDoc, settle } from './helpers/loop-host';

function ship(): { bytes: Uint8Array; turret: number; hull: number } {
  let d = api.applyEdit(api.newDesign('spacecraft', 'Pieces'), api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-60, -60, -20], [60, 60, 20])) })).design;
  const hull = d.parts.at(-1)!.id;
  d = api.applyEdit(d, api.addPartOfType('Turret', { faces: api.box([10, 0, 0], [14, 6, 8]) }, {}, { group: 'Gun' })).design;
  return { bytes: api.saveDesign(d), turret: d.parts.at(-1)!.id, hull };
}

const opened = async (): Promise<{ host: DocumentHost; turret: number; hull: number }> => {
  const { bytes, turret, hull } = ship();
  return { host: (await loopDoc().open(bytes, null)).host as DocumentHost, turret, hull };
};

/** A session start about the origin, one pixel 0.1 ft, the pointer 50 px right of the pivot; `over` adds what the piece plan carries. */
function start(a: ReturnType<typeof pieceBegin>): TransformStart {
  return {
    mode: a[0], ids: a[1], pivot: a[2], viewRight: [1, 0, 0], viewUp: [0, 0, 1], viewToward: [0, -1, 0], ftPerPx: 0.1, pivotPx: [100, 100], startPx: [150, 100],
    units: 'm', snapFt: 0.5 * FEET_PER_METER, ...a[5],
  };
}
const typeIn = (s: TransformSession, text: string): void => {
  for (const c of text) s.modal({ typed: c });
};
const plan = { center: [0, 0, 0] as api.Vec3, each: null };

/** A ViewPane stand-in holding session `s`, with the view's own key, cancel and end run on it; Esc is sent through key. */
function escapeIn(s: TransformSession, scene: unknown): { handled: boolean; pane: { transform: TransformSession | null } } {
  const proto = ViewPane.prototype as unknown as Record<string, (...a: never[]) => unknown>;
  const pane: Record<string, unknown> = {
    transform: s, handleDrag: null, elements: null, subject: null, dup: null, extruding: null, held: null, scene,
    landingKeys: new LandingKeys(() => true), gizmo: { setHover: () => undefined }, host: { tell: () => undefined }, ungrab: () => undefined, lockLines: { set: () => undefined }, element: { dataset: {} },
    ctx: { status: () => undefined, keymap: () => KEYMAP }, viewport: { invalidate: () => undefined }, marks: { userActed: () => undefined }, extras: { end: () => undefined },
  };
  for (const name of ['key', 'cancel', 'end']) pane[name] = proto[name];
  const handled = (pane.key as (e: unknown) => boolean).call(pane, { code: 'Escape', ctrlKey: false, shiftKey: false, altKey: false, metaKey: false, preventDefault: () => undefined });
  return { handled, pane: pane as { transform: TransformSession | null } };
}
const bytes = (h: { design: api.Design }): Uint8Array => api.saveDesign(h.design);

describe('turret pieces by hand', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it('the choice is Whole to start with, per selection, and goes back to Whole when the selection changes', async () => {
    const { host, turret, hull } = await opened();
    const sel = new Selection();
    sel.set([turret]);
    expect(turretOf(host.design, sel.ids)).toBe(turret);
    expect(pieceNow(sel)).toBe('whole');
    choosePiece(sel, 'gun');
    expect(pieceNow(sel)).toBe('gun');
    sel.set([hull]);
    expect(pieceNow(sel)).toBe('whole');
    sel.set([turret]);
    expect(pieceNow(sel)).toBe('whole');
    // The same selection again keeps the choice; two parts have no piece choice.
    choosePiece(sel, 'base');
    sel.set([turret]);
    expect(pieceNow(sel)).toBe('base');
    sel.set([turret, hull]);
    expect(turretOf(host.design, sel.ids)).toBeNull();
    expect(PIECE_CHOICES).toEqual(['whole', 'base', 'gun', 'screen', 'gunner']);
  });

  it('a gun drag moves only the gun, as core moves it, and is one undo step', async () => {
    const { host, turret } = await opened();
    const sel = new Selection();
    sel.set([turret]);
    choosePiece(sel, 'gun');
    const before = bytes(host);
    const a = pieceBegin('move', [turret], plan, undefined, host.design, sel);
    expect(a[5]).toMatchObject({ piece: { id: turret, piece: 'gun' } });
    const s = new TransformSession(start(a));
    s.modal('axisX');
    typeIn(s, '2');
    const m = s.matrix();
    expect(s.label()).toBe(TEXT.transform.onPiece(TEXT.transform.move, TEXT.transform.pieces.gun));
    // The edit is core's moveTurretPiece of the gun alone.
    expect(transformEdits(s)).toEqual([api.moveTurretPiece(turret, 'gun', m)]);
    // The 3D view draws no turret moving while it runs.
    expect(s.previewIds).toEqual([]);
    await commitOrReport(host, s, () => undefined);
    await settle();
    expect(host.undoLabel).toBe(s.label());
    const piece = bytes(host);
    expect(piece).not.toEqual(before);
    expect(piece).toEqual(api.saveDesign(api.applyEdit(api.loadDesign(before), api.moveTurretPiece(turret, 'gun', m)).design));
    // Whole is S1's move: another result, since the turret's other pieces move with it.
    const whole = api.saveDesign(api.applyEdit(api.loadDesign(before), api.transformParts([turret], m)).design);
    expect(piece).not.toEqual(whole);
    // One undo takes the whole drag back.
    await host.undo();
    expect(host.undoLabel).toBeNull();
    expect(bytes(host)).toEqual(before);
  });

  it('each piece sends G, R and S to its own edit, and Whole to transformParts', async () => {
    const { host, turret } = await opened();
    const sel = new Selection();
    sel.set([turret]);
    for (const piece of ['base', 'gun', 'screen', 'gunner'] as const) {
      choosePiece(sel, piece);
      for (const mode of ['move', 'rotate', 'scale'] as const) {
        const a = pieceBegin(mode, [turret], plan, undefined, host.design, sel);
        const s = new TransformSession(start(a));
        s.pointer([180, 120], { ctrl: false, shift: false });
        expect(transformEdits(s), `${piece} ${mode}`).toEqual([api.moveTurretPiece(turret, piece, s.matrix())]);
        expect(s.piece).toEqual({ id: turret, piece });
      }
    }
    choosePiece(sel, 'whole');
    const a = pieceBegin('move', [turret], plan, undefined, host.design, sel);
    expect(a[5]).toEqual({ each: null });
    const s = new TransformSession(start(a));
    s.pointer([180, 120], { ctrl: false, shift: false });
    expect(transformEdits(s)).toEqual([api.transformParts([turret], s.matrix())]);
    expect(s.piece).toBeNull();
    expect(s.previewIds).toEqual([turret]);
    expect(s.label()).toBe(TEXT.transform.move);
  });

  it('a piece choice does nothing to a selection of another part or of several', async () => {
    const { host, turret, hull } = await opened();
    const sel = new Selection();
    sel.set([hull]);
    choosePiece(sel, 'gun');
    expect(pieceBegin('move', [hull], plan, undefined, host.design, sel)[5]).toEqual({ each: null });
    sel.set([turret, hull]);
    choosePiece(sel, 'gun');
    expect(pieceBegin('move', [turret, hull], plan, undefined, host.design, sel)[5]).toEqual({ each: null });
  });

  it('a refused piece move (a scale of 0) changes nothing and makes no step', async () => {
    const { host, turret } = await opened();
    const sel = new Selection();
    sel.set([turret]);
    choosePiece(sel, 'gun');
    const before = bytes(host);
    const said: string[] = [];
    const s = new TransformSession(start(pieceBegin('scale', [turret], plan, undefined, host.design, sel)));
    typeIn(s, '0');
    await commitOrReport(host, s, (t) => void said.push(t));
    await settle();
    expect(bytes(host)).toEqual(before);
    expect(host.undoLabel).toBeNull();
    expect(said.length).toBeGreaterThan(0);
    // commitTransform is the other way in: it rejects with core's refusal.
    await expect(commitTransform(host, new TransformSession(start(pieceBegin('scale', [turret], plan, undefined, host.design, sel))))).resolves.toBeNull();
  });

  it('the Piece row shows for one turret in object mode, marks the choice, and each button chooses', async () => {
    const { host, turret, hull } = await opened();
    const sel = new Selection();
    const row = new PieceRow(sel, () => host.design);
    const t = TEXT.item.piece;
    sel.set([hull]);
    row.show(true);
    expect(row.element.hidden).toBe(true);
    sel.set([turret]);
    row.show(true);
    expect(row.element.hidden).toBe(false);
    const buttons = (row.element as unknown as FakeEl).querySelectorAll('button');
    expect(buttons.map((b) => b.textContent)).toEqual([t.whole, t.base, t.gun, t.screen, t.gunner]);
    expect(buttons[0]!.classList.contains('current')).toBe(true);
    buttons[2]!.click();
    expect(pieceNow(sel)).toBe('gun');
    expect(row.element.querySelector('[data-piece="gun"]')!.classList.contains('current')).toBe(true);
    expect(row.element.querySelector('[data-piece="whole"]')!.classList.contains('current')).toBe(false);
    // Edit mode hides it.
    row.show(false);
    expect(row.element.hidden).toBe(true);
    // The selection changing sends the choice back to Whole.
    row.show(true);
    sel.set([hull]);
    sel.set([turret]);
    row.show(true);
    expect(row.element.querySelector('[data-piece="whole"]')!.classList.contains('current')).toBe(true);
    let heard = 0;
    const off = onPieceChoice(() => heard++);
    choosePiece(sel, 'base');
    expect(heard).toBe(1);
    off();
    row.dispose();
  });

  it('each piece turns and scales about its own point; the header\'s Cursor still applies', async () => {
    const { host, turret } = await opened();
    const sel = new Selection();
    sel.set([turret]);
    const home = api.turretPiecePivots(host.design, turret)!;
    const far = { center: [100, 100, 100] as api.Vec3, each: null };
    for (const piece of ['base', 'gun', 'gunner'] as const) {
      choosePiece(sel, piece);
      const a = pieceBegin('rotate', [turret], far, undefined, host.design, sel, 'median');
      expect(a[2], piece).toEqual(home[piece]);
      for (const mode of ['rotate', 'scale'] as const) {
        const s = new TransformSession(start(pieceBegin(mode, [turret], far, undefined, host.design, sel, 'median')));
        if (mode === 'rotate') typeIn(s, '30');
        else s.pointer([250, 100], { ctrl: false, shift: false });
        expect(s.isIdentity(), `${piece} ${mode}`).toBe(false);
        const after = api.applyEdits(host.design, transformEdits(s)).design;
        const now = api.turretPiecePivots(after, turret)!;
        for (let k = 0; k < 3; k++) expect(now[piece]![k]!, `${piece} ${mode}`).toBeCloseTo(home[piece]![k]!, 4);
      }
      // A pivot the user picks wins: the 3D cursor, and the active element, over the piece's own point.
      expect(pieceBegin('rotate', [turret], far, undefined, host.design, sel, 'cursor')[2]).toEqual(far.center);
      expect(pieceBegin('rotate', [turret], far, undefined, host.design, sel, 'active')[2], piece).toEqual(far.center);
    }
    // A piece the turret has none of (no gunner screen) turns about the header's plan.
    choosePiece(sel, 'screen');
    expect(home.screen).toBeNull();
    expect(pieceBegin('rotate', [turret], far, undefined, host.design, sel, 'median')[2]).toEqual(far.center);
  });

  it('the preview moves the piece that was chosen, not always the base', async () => {
    const { host, turret } = await opened();
    const sel = new Selection();
    sel.set([turret]);
    const drawn = new Map<string, unknown>();
    let last: unknown = null;
    const scene = { setStatePreview: (_id: number, shown: unknown) => void (last = shown), setPreview: () => undefined };
    const pieces = ['base', 'gun', 'gunner'] as const;
    for (const piece of pieces) {
      choosePiece(sel, piece);
      const s = new TransformSession(start(pieceBegin('move', [turret], plan, undefined, host.design, sel)));
      s.modal('axisX');
      typeIn(s, '2');
      showMoved(scene as never, host.design, s);
      const want = drawnOf(api.applyEdits(host.design, [api.moveTurretPiece(turret, piece, s.matrix())]).design, turret);
      expect(last, piece).toEqual(want);
      drawn.set(piece, want.position);
    }
    // The choice matters: moving the gun leaves other faces than moving the base does.
    expect(drawn.get('gun')).not.toEqual(drawn.get('base'));
    expect(drawn.get('gunner')).not.toEqual(drawn.get('base'));
  });

  it('a piece session draws the turret with the piece moved, the rest as it was, and Esc leaves nothing', async () => {
    const { host, turret } = await opened();
    const sel = new Selection();
    sel.set([turret]);
    choosePiece(sel, 'base');
    const calls: { id: number; faces: unknown; owner?: string }[] = [];
    const moved: unknown[] = [];
    const scene = {
      setStatePreview: (id: number, shown: unknown, owner?: string) => void calls.push({ id, faces: shown, owner }),
      setPreview: (...a: unknown[]) => void moved.push(a),
    };
    const s = new TransformSession(start(pieceBegin('move', [turret], plan, undefined, host.design, sel)));
    s.modal('axisX');
    typeIn(s, '2');
    showMoved(scene as never, host.design, s);
    expect(moved).toEqual([]);
    expect(calls).toHaveLength(1);
    const shown = calls[0]!.faces as DrawArrays;
    expect(calls[0]!.owner).toBe('piece');
    // The drawing is what the committed edit would leave of the turret.
    const want = drawnOf(api.applyEdits(host.design, transformEdits(s)).design, turret);
    expect(shown).toEqual(want);
    // The base moved 2 m along X and nothing else did: the drawn turret differs from the stored one.
    const was = drawnOf(host.design, turret);
    expect(shown.position).not.toEqual(was.position);
    const xs = (a: DrawArrays): number[] => [...a.position.filter((_, k) => k % 3 === 0)];
    expect(Math.min(...xs(shown)) - Math.min(...xs(was))).toBeCloseTo(2 * FEET_PER_METER, 4);
    // Esc: the scene gets the turret's own drawing back.
    dropMoved(scene as never, [turret]);
    expect(calls).toHaveLength(2);
    expect(calls[1]).toMatchObject({ id: turret, faces: null, owner: 'piece' });
    // The design itself never changed, and no step was made.
    expect(host.undoLabel).toBeNull();
    // Esc in the view itself ends the session and takes the piece's drawing off, through ViewPane's own key path.
    showMoved(scene as never, host.design, s);
    expect(calls.at(-1)!.faces).not.toBeNull();
    const esc = escapeIn(s, scene);
    expect(esc.handled).toBe(true);
    expect(esc.pane.transform).toBeNull();
    expect(calls.at(-1)).toMatchObject({ id: turret, faces: null, owner: 'piece' });
    // Whole parts still go through setPreview, with no state preview.
    choosePiece(sel, 'whole');
    const w = new TransformSession(start(pieceBegin('move', [turret], plan, undefined, host.design, sel)));
    const [movesBefore, callsBefore] = [moved.length, calls.length];
    showMoved(scene as never, host.design, w);
    expect(moved).toHaveLength(movesBefore + 1);
    expect(calls).toHaveLength(callsBefore);
  });

  it('the release after a confirmed piece drag takes the piece\'s drawing off, and so does a refusal, through the view\'s own release', async () => {
    const { host, turret } = await opened();
    const sel = new Selection();
    sel.set([turret]);
    choosePiece(sel, 'gun');
    const calls: { id: number; faces: unknown; owner?: string }[] = [];
    const scene = { setStatePreview: (id: number, shown: unknown, owner?: string) => void calls.push({ id, faces: shown, owner }), setPreview: () => undefined };
    const s = new TransformSession(start(pieceBegin('move', [turret], plan, undefined, host.design, sel)));
    s.modal('axisX');
    typeIn(s, '1');
    const proto = ViewPane.prototype as unknown as Record<string, (...a: never[]) => unknown>;
    let drawn = 0;
    const pane: Record<string, unknown> = { held: null, scene, viewport: { invalidate: () => void drawn++ } };
    pane.release = proto.release;
    for (const sent of [true, false]) {
      calls.length = 0;
      drawn = 0;
      showMoved(scene as never, host.design, s);
      expect(calls.at(-1)!.faces).not.toBeNull();
      // The held piece session, as confirm leaves it before the step comes back (sent) or when a refusal came.
      pane.held = { ids: s.ids, sent };
      (pane.release as () => void).call(pane);
      expect(calls.at(-1)).toMatchObject({ id: turret, faces: null, owner: 'piece' });
      expect(pane.held).toBeNull();
      expect(drawn).toBe(1);
    }
  });
});
