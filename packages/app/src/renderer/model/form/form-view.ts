// SPDX-License-Identifier: MIT
// A form in the 3D view: the lines of its sections while its pane is there, amber for the one in hand and white for what is pointed at; its skin while
// something is dragged, drawn by the page in place of the part; and the hand in the view that Loft has while a form is new: a click along it adds a
// section, the rings and dots of its sections are dragged, X or Delete over a ring takes its section out, and Esc gives the view's clicks back.
//
// The lines and the skin are asked for at every move of a drag and drawn once a frame.
import * as api from '@drydock-soh/core/api';
import * as THREE from 'three';
import { TEXT } from '../../../shared/text';
import { noAnswer } from '../../core-log';
import type { SheetDrag } from '../../drawing/draw-sheet';
import { VIEW_COLOURS } from '../../theme';
import { formatLength } from '../../units';
import type { LoftInput } from '../../view/loft-input';
import { LoftPreview } from '../../view/loft-preview';
import { alongAtRay, dragAlong, draggedBy, grabbedValue, grabDirection, handlePoint, loftHandleAt, ringWorld, sectionHandles, type LoftGrab } from '../loft-handles';
import type { FormActs } from './form-acts';
import { holeRingWorld, railWorld } from './form-shape';
import type { FormState } from './form-state';

type Px = readonly [number, number];
const { picked: AMBER, light: WHITE } = VIEW_COLOURS.sheet;

/** What of the lines: its color, how strong, and whether the ship hides it. */
const LOOKS = {
  rest: { color: AMBER, opacity: 0.28 },
  hand: { color: AMBER, opacity: 1 },
  hot: { color: WHITE, opacity: 1 },
  other: { color: WHITE, opacity: 0.75 },
} as const;
type Look = keyof typeof LOOKS;

/** A skin drawn in this time is drawn at every frame. */
const FAST_MS = 8;

/** A drag of a ring or dot under way: what it took, the pointer's last place, and the feet so far. */
interface Grabbed {
  readonly g: LoftGrab;
  readonly drag: SheetDrag;
  last: Px;
  ft: number;
}

export class FormInView {
  private readonly group = new THREE.Group();
  private readonly lines = new Map<Look, THREE.LineSegments<THREE.BufferGeometry, THREE.LineBasicMaterial>>();
  private readonly skin = new LoftPreview();
  /** The parts whose place the skin takes now. */
  private hiding: readonly number[] = [];
  private takingNow = false;
  private grabbed: Grabbed | null = null;
  private hotGrab: LoftGrab | null = null;
  private due = false;
  private gone = false;
  /** Until then the skin rests: one that takes long leaves the pane half of the time. */
  private restUntil = 0;
  private resting: ReturnType<typeof setTimeout> | null = null;
  private readonly offs: (() => void)[] = [];
  private readonly told = new Set<() => void>();

  /** `shown`: whether the form's pane is there, and its lines with it. */
  constructor(private readonly state: FormState, private readonly acts: FormActs, private readonly shown: () => boolean) {
    const { view, slot } = state.ctx;
    this.group.name = 'form sections';
    for (const [name, look] of Object.entries(LOOKS) as [Look, (typeof LOOKS)[Look]][]) {
      const line = new THREE.LineSegments(new THREE.BufferGeometry(), new THREE.LineBasicMaterial({ ...look, transparent: true, depthTest: false, depthWrite: false }));
      line.frustumCulled = false;
      line.renderOrder = name === 'rest' ? 5 : 6;
      this.lines.set(name, line);
      this.group.add(line);
    }
    view.scene.overlays.add(this.group, this.skin.group);
    this.offs.push(
      state.onChange((what) => {
        if (what === 'form') this.letGo();
        if (what !== 'reach') this.wish();
      }),
      // A tool in the slot has the view's clicks.
      slot.onChange(() => {
        if (slot.now) this.letGo();
      }),
      view.edit.onChange(() => {
        if (view.edit.on) this.letGo();
      }),
      // Read by the smoke test: where each section's dots fall on screen, for the camera of each draw.
      view.onDraw(() => {
        const f = this.takingNow ? state.shape : null;
        if (!f) return;
        const at = (p: api.Vec3): number[] => this.project(p).map(Math.round);
        view.element.dataset.loftHandles = JSON.stringify(f.sections.map((_, i) => {
          const h = sectionHandles(f, i);
          return { centre: at(h.centre), side: h.side.map(at), top: h.top.map(at) };
        }));
      }),
    );
  }

  // ------------------------------------------------------------------ the drawing

  /** Draws again at the next frame. */
  wish(): void {
    if (this.due || this.gone) return;
    this.due = true;
    const run = (): void => {
      this.due = false;
      if (!this.gone) this.draw();
    };
    if (typeof requestAnimationFrame === 'function') requestAnimationFrame(run);
    else queueMicrotask(run);
  }

  private draw(): void {
    const { state } = this;
    const at: Record<Look, number[]> = { rest: [], hand: [], hot: [], other: [] };
    const ring = (to: Look, f: api.FormShape, i: number): void => {
      const r = ringWorld(f, i);
      r.forEach((p, k) => at[to].push(...p, ...r[(k + 1) % r.length]!));
    };
    const { shape: f, hot, section } = state;
    if (state.ctx.view.edit.on) {
      // Its points are what one works on there.
    } else if (this.shown() && f) {
      const focus = state.focus;
      const over = hot && 'section' in hot ? hot.section : (this.hotGrab?.kind === 'ring' ? this.hotGrab.index : null);
      f.sections.forEach((_, i) => ring(focus === 'outer' && i === section ? 'hand' : i === over ? 'hot' : 'rest', f, i));
      for (const h of f.holes ?? []) {
        const holeFocused = focus === h.id;
        f.sections.forEach((_, i) => {
          const look: Look = holeFocused && i === section ? 'hand' : 'rest';
          for (const pts of holeRingWorld(f, h, i)) {
            pts.forEach((p, k) => at[look].push(...p, ...pts[(k + 1) % pts.length]!));
          }
        });
      }
      const hotCorner = hot && 'corner' in hot ? hot.corner : null;
      const railCorner = hotCorner ?? state.corner;
      const railShape = state.activeShape;
      if (railCorner !== null && railShape) {
        const railLook: Look = hotCorner !== null ? 'hot' : 'hand';
        for (const pts of railWorld(railShape, railCorner)) {
          for (let k = 0; k + 1 < pts.length; k++) at[railLook].push(...pts[k]!, ...pts[k + 1]!);
        }
      }
    } else if (this.shown() && hot && 'form' in hot) {
      const other = state.forms.find((x) => x.part === hot.form)?.shape;
      other?.sections.forEach((_, i) => ring('other', other, i));
    }
    for (const [name, line] of this.lines) {
      line.geometry.dispose();
      line.geometry = new THREE.BufferGeometry();
      line.geometry.setAttribute('position', new THREE.Float32BufferAttribute(at[name], 3));
      line.visible = at[name].length > 0;
    }
    const dots = this.takingNow && f ? f.sections.flatMap((_, i) => {
      const h = sectionHandles(f, i);
      return [h.centre, ...h.side, ...h.top];
    }) : [];
    const held = this.grabbed?.g ?? this.hotGrab;
    this.skin.showHandles([], dots, { ring: null, dot: f && held && held.kind !== 'ring' && held.index < f.sections.length ? handlePoint(f, held) : null });
    this.drawSkin();
    state.ctx.view.viewport.invalidate();
  }

  /** The form as a drag has it, on both sides of the ship, until the step is made. What stands on it follows then. */
  private drawSkin(): void {
    const { state } = this;
    const { scene, element } = state.ctx.view;
    if (!state.isAhead || state.shape === state.stored) {
      if (!this.hiding.length) return;
      this.hiding = [];
      scene.hideParts(null);
      this.skin.show(null);
      delete element.dataset.loftPreview;
      return;
    }
    const began = performance.now();
    if (began < this.restUntil) {
      this.resting ??= setTimeout(() => {
        this.resting = null;
        this.wish();
      }, this.restUntil - began);
      return;
    }
    const { copies } = state;
    let faces: readonly api.Face[];
    try {
      faces = copies.flatMap((c) => api.formFaces(c.shape));
    } catch (err) {
      // Its line crosses itself, say: what was drawn last stays until it can be made again.
      noAnswer('a form as it is dragged', err);
      return;
    }
    this.skin.show(faces, state.plain);
    element.dataset.loftPreview = String(this.skin.triangles); // read by the smoke test
    this.hiding = copies.map((c) => c.part);
    scene.hideParts(this.hiding);
    const now = performance.now();
    this.restUntil = now - began > FAST_MS ? now + (now - began) : 0;
  }

  // ------------------------------------------------------------------ the hand

  /** The view's clicks and drags are the new form's. */
  get taking(): boolean {
    return this.takingNow;
  }
  /** Calls `fn` when that changes; answers what stops it. */
  onTaking(fn: () => void): () => void {
    this.told.add(fn);
    return () => void this.told.delete(fn);
  }
  take(): void {
    if (this.takingNow || this.gone) return;
    const input: LoftInput = {
      click: (ray) => this.click(ray.origin.toArray(), ray.direction.toArray()),
      cancel: () => this.letGo(),
      grab: (px) => this.grab(px),
      drag: (px, mods) => this.drag(px, mods),
      drop: (keep) => this.drop(keep),
      hover: (px) => this.hover(px),
      remove: (px) => this.removeAt(px),
    };
    this.state.ctx.view.pickStations(input);
    this.turn(true);
  }
  letGo(): void {
    if (!this.takingNow) return;
    this.state.ctx.view.pickStations(null);
    this.hotGrab = null;
    delete this.state.ctx.view.element.dataset.loftHandles;
    this.turn(false);
  }
  private turn(on: boolean): void {
    this.takingNow = on;
    for (const fn of [...this.told]) fn();
    this.wish();
  }

  private readonly project = (p: api.Vec3): [number, number] => this.state.ctx.view.viewport.project(p);
  private under(px: Px): LoftGrab | null {
    const { shape, free } = this.state;
    return shape && free ? loftHandleAt(shape, this.project, px) : null;
  }

  /** A click: a section at the pointer's place along the form, past its ends too. */
  private click(origin: api.Vec3, dir: api.Vec3): void {
    const { shape, ctx } = this.state;
    const at = shape && alongAtRay(shape, origin, dir);
    if (at === null) return ctx.status(TEXT.model.form.view.noPlace, 'problem');
    void this.acts.addSection(at, true);
  }
  private grab(px: Px): boolean {
    const g = this.under(px);
    const base = this.state.shape;
    if (!g || !base) return false;
    const { ctx, reach } = this.state;
    const t = TEXT.model.form;
    const label = g.kind === 'ring' ? t.label.section : g.kind === 'centre' ? t.label.shift : t.label.size;
    this.state.pickSection(g.index);
    const drag = this.acts.drag(base, label, ([ft], _, m) => draggedBy(base, g, ft, reach, { snap: m.ctrl, fine: m.shift, step: ctx.gridSnap().gridFt }), (now) => this.words(now, g));
    this.grabbed = { g, drag, last: px, ft: 0 };
    return true;
  }
  private words(f: api.FormShape, g: LoftGrab): string {
    const t = TEXT.model.form;
    const what = g.kind === 'ring' ? t.card.along[f.axis] : g.kind === 'centre' ? t.card.center[f.axis] : g.kind === 'side' ? t.card.width : t.card.height;
    return t.view.dragging(g.index + 1, what, formatLength(grabbedValue(f, g), this.state.ctx.units()));
  }
  private drag(px: Px, m: { readonly shift: boolean; readonly ctrl: boolean }): void {
    const { grabbed: x, state } = this;
    const f = state.shape;
    if (!x || !f) return;
    const ft = dragAlong(this.project, handlePoint(f, x.g), grabDirection(f, x.g), x.last, px, m.shift);
    x.last = px;
    if (ft === null) return;
    x.ft += ft;
    x.drag.to([x.ft, 0], { ...m, alt: false });
    if (state.shape) state.ctx.status(this.words(state.shape, x.g));
  }
  private drop(keep: boolean): void {
    const x = this.grabbed;
    if (!x) return;
    this.grabbed = null;
    if (keep) void x.drag.release();
    else {
      x.drag.cancel();
      if (x.ft !== 0) this.state.ctx.status('');
    }
    this.wish();
  }
  private hover(px: Px): void {
    const g = this.under(px);
    if (JSON.stringify(g) === JSON.stringify(this.hotGrab)) return;
    this.hotGrab = g;
    this.wish();
  }
  private removeAt(px: Px): boolean {
    const g = this.under(px);
    if (!g) return false;
    this.hotGrab = null;
    void this.acts.deleteSection(g.index);
    return true;
  }

  dispose(): void {
    this.letGo();
    this.gone = true;
    if (this.resting !== null) clearTimeout(this.resting);
    for (const off of this.offs.splice(0)) off();
    const { scene } = this.state.ctx.view;
    if (this.hiding.length) scene.hideParts(null);
    scene.overlays.remove(this.group, this.skin.group);
    for (const line of this.lines.values()) {
      line.geometry.dispose();
      line.material.dispose();
    }
    this.skin.dispose();
    this.told.clear();
  }
}
