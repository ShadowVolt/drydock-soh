// SPDX-License-Identifier: MIT
// A hull tool's panel over a real design in the worker loop, with the arrow, the number at the pointer and Slice's plane as the view has them, and nothing else of the page
// but a small DOM: a box hull in edit mode, seen from above at 10 px a foot with the origin at (200, 200), or from where `looks` says. `drag` presses and moves the pointer
// on the window, as a hand does. The caller installs the DOM (helpers/fake-dom.ts) first.
import { vi } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import type { PreviewAnswer } from '../../src/shared/doc-protocol';
import type { HullToolOp } from '../../src/shared/hull-tool-list';
import { KEYMAP } from '../../src/shared/keys';
import type { DocumentHost } from '../../src/renderer/document';
import { EditSelection, topologyOf, type ElementMode } from '../../src/renderer/model/edit-selection';
import { MoveMemory } from '../../src/renderer/model/element-transform';
import { hullTool } from '../../src/renderer/model/hull-tools';
import { ToolPanel } from '../../src/renderer/model/tool-panel';
import { PlaneGizmo } from '../../src/renderer/view/plane-gizmo';
import { ToolPointer } from '../../src/renderer/view/press';
import { PullArrow } from '../../src/renderer/view/pull-arrow';
import { FakeEl } from './fake-dom';
import { loopDoc, settle } from './loop-host';

type Px = readonly [number, number];
type V = api.Vec3;

const cross = (a: V, b: V): V => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const dot = (a: V, b: V): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const unit = (a: V): V => [a[0] / Math.hypot(...a), a[1] / Math.hypot(...a), a[2] / Math.hypot(...a)];

/** A flat view from the side `toward` points to, 10 px a foot, the origin at (200, 200); upright by the ship, or by +y seen from above. */
export function looks(toward: V) {
  const t = unit(toward);
  const right = unit(cross(Math.abs(t[2]) > 0.99 ? [0, 1, 0] : [0, 0, 1], t));
  const up = cross(t, right);
  const camera = new THREE.OrthographicCamera();
  camera.quaternion.setFromRotationMatrix(new THREE.Matrix4().makeBasis(new THREE.Vector3(...right), new THREE.Vector3(...up), new THREE.Vector3(...t)));
  return {
    webgl: true,
    camera,
    invalidate: () => undefined,
    project: (p: V): [number, number] => [200 + 10 * dot(p, right), 200 - 10 * dot(p, up)],
    feetPerPixelAt: () => 0.1,
    basis: () => ({ right, up, toward: t }),
    ray: (px: Px): THREE.Ray => {
      const [x, y] = [(px[0] - 200) / 10, (200 - px[1]) / 10];
      return new THREE.Ray(new THREE.Vector3(...right).multiplyScalar(x).add(new THREE.Vector3(...up).multiplyScalar(y)).add(new THREE.Vector3(...t).multiplyScalar(100)), new THREE.Vector3(...t).negate());
    },
  };
}

/** An event as the window gets it, with the fields that a drag reads. */
export const windowEvent = (type: string, fields: object): Event => Object.assign(new Event(type, { cancelable: true }), fields);

/** The box's faces whose way out is along `way`, by their places: those whose points are farthest that way. */
export function facesToward(sel: EditSelection, way: V): number[] {
  const t = sel.topology;
  const most = Math.max(...t.points.map((p) => dot(p, way)));
  return t.faces.flatMap((c, f) => (c.every((i) => dot(t.points[i]!, way) > most - 1e-6) ? [f] : []));
}

export async function toolRig(o: { readonly toward?: V; readonly mode?: ElementMode } = {}) {
  vi.stubGlobal('window', Object.assign(new EventTarget(), { drydock: {} }));
  vi.stubGlobal('HTMLElement', FakeEl);
  vi.stubGlobal('CSS', { escape: (s: string) => s });
  const doc = loopDoc();
  const { host } = (await doc.open(api.saveDesign(api.newDesign('spacecraft', 'T')), null)) as { host: DocumentHost };
  await host.edit('box', [api.addPartOfType('Hull', { faces: api.box([-5, -5, -5], [5, 5, 5]) })]);
  await settle();
  const part = host.design.parts[0]!.id;
  const facesNow = (): api.Face[] => api.shownFaces(host.design, part)!.faces as api.Face[];

  // Edit mode's side: its pick, and what it does after a step (EditMode.onPartChanged).
  const sel = new EditSelection(part, topologyOf(facesNow()), o.mode ?? 'faces');
  const moves = new MoveMemory();
  let mark = host.mark;
  let shown = facesNow();
  host.onChange((_e, by) => {
    const step = moves.stepped(mark, host.mark, by);
    mark = host.mark;
    const now = facesNow();
    if (now === shown) return;
    shown = now;
    sel.carryTo(topologyOf(now), step && 'map' in step ? step.map : undefined);
    if (step && 'restore' in step) sel.restore(step.restore);
  });

  const viewport = looks(o.toward ?? [0, 0, 1]);
  const off = new Set<string>();
  const drawn: (Extract<PreviewAnswer, { ok: true }> | null)[] = [];
  const said: string[] = [];
  const at = (e: MouseEvent): Px => (e as unknown as { px: Px }).px;
  const element = new FakeEl('div');
  const toolPointer = new ToolPointer();
  const nothing = (): (() => void) => () => undefined;
  const view = {
    element, viewport, toolPointer, activeTool: 'move', host,
    get handlesOff(): boolean {
      return off.size > 0;
    },
    setHandlesOff: (who: string, on: boolean) => void (on ? off.add(who) : off.delete(who)),
    handlePlace: () => null,
    busy: () => false,
    onUnits: nothing,
    steps: { onCaughtUp: nothing },
    scene: { boxOf: () => ({ min: [-5, -5, -5], max: [5, 5, 5] }), object: () => null },
    toolPreview: { show: (a: Extract<PreviewAnswer, { ok: true }> | null) => void drawn.push(a), planes: { show: () => undefined }, extent: () => null, group: new THREE.Group() },
    edit: {
      on: true, part, selection: sel, moves, onChange: nothing, dragFrame: () => null, hoverLoop: () => undefined, hoveredEdge: () => null, redrawLoop: () => undefined,
      body: { subject: null, shape: null, commits: (e: api.Edit[]) => e, step: (l: string) => l, putBack: <T>(s: T): T => s },
      bodyDrag: { on: false, to: () => undefined, end: () => undefined },
    },
  } as Record<string, unknown>;

  let panel: ToolPanel | null = null;
  const close = (): void => {
    const was = panel;
    panel = null;
    was?.dispose();
  };
  const ctx = {
    view, session: { host }, status: (t: string) => void said.push(t), units: () => 'ft', keymap: () => KEYMAP, gridSnap: () => ({ snapFt: 1, gridFt: 1 }), choices: { pivot: 'median' },
    selection: { ids: [part], active: part, onChange: nothing }, actions: { register: nothing },
  };
  let open_: HullToolOp | null = null;
  /** As the slot does it: the tool that is open already takes the pick anew. */
  const open = (op: HullToolOp): void => {
    if (panel && open_ === op) return panel.retake();
    close();
    open_ = op;
    panel = new ToolPanel(ctx as never, hullTool(op), close);
  };
  const pull = new PullArrow(view as never, { at, open, keymap: () => KEYMAP });
  view.pull = pull;
  const gizmo = new PlaneGizmo(viewport, { at, units: () => 'ft', snapFt: () => 1, invalidate: () => undefined, snapAt: () => null, keymap: () => KEYMAP, number: () => pull.number });
  view.planeGizmo = gizmo;

  const fire = (type: string, fields: object): void => void window.dispatchEvent(windowEvent(type, fields));
  return {
    host, part, sel, view, viewport, pull, gizmo, toolPointer, off, drawn, said, open, close,
    get panel(): ToolPanel | null {
      return panel;
    },
    /** The panel's rows. */
    get rows(): FakeEl {
      return panel!.element as unknown as FakeEl;
    },
    field: (key: string): FakeEl => (panel!.element as unknown as FakeEl).querySelector(`input[data-path="${key}"]`)!,
    /** Types `text` into field `key` and leaves it. */
    type: async (key: string, text: string): Promise<void> => {
      const f = (panel!.element as unknown as FakeEl).querySelector(`input[data-path="${key}"]`)!;
      f.fire('focus');
      f.value = text;
      f.fire('change');
      await settle();
    },
    pick: (way: V): void => sel.setMany(facesToward(sel, way), 'replace'),
    move: (px: Px, keys: object = {}): void => fire('pointermove', { px, buttons: 1, ...keys }),
    release: async (): Promise<void> => {
      fire('pointerup', { button: 0 });
      await settle();
    },
    key: (code: string): void => fire('keydown', { code }),
    /** The number at the pointer; null while none stands there. */
    number: (): string | null => {
      const e = pull.number.element as unknown as FakeEl;
      return e.hidden ? null : e.text();
    },
    /** The ship's own box. */
    extent: (d = host.design): { min: V; max: V } => {
      const at = (api.getPart(d, part)!.faces as api.Face[]).flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos)));
      const of = (fn: (...x: number[]) => number): V => [0, 1, 2].map((k) => fn(...at.map((p) => p[k]!))) as unknown as V;
      return { min: of(Math.min), max: of(Math.max) };
    },
    settle,
    dispose: (): void => {
      close();
      pull.dispose();
      gizmo.dispose();
      vi.unstubAllGlobals();
    },
  };
}
export type ToolRig = Awaited<ReturnType<typeof toolRig>>;
