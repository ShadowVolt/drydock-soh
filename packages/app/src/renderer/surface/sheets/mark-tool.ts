// SPDX-License-Identifier: MIT
// The Mark tool of the Surface tab (design 2026-12-14 §8.2): lettering, a picture or a name from the game follows the
// pointer over the hull, green where it fits and red with the reason where it does not, and a click places it. The preview
// and the click build their MarkSpec in one place (spot) and ask core's markSpot with it, so what is green goes in. The
// base class here (ViewTool) is what the Mark and Panel Lines tools share: while one is on it takes the view's clicks
// (ToolPointer), asks its questions at most once a frame, and takes all it drew out of the view when it is put down, by
// Esc, by another tool or by a step of Claude's; a change of tab leaves it on.
//
// Prior art: decal placement in game editors (Unreal, DECALmachine), which previews the decal on the surface under the
// pointer; the eyedropper here (eyedropper.ts) for taking the view's presses.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { actionFor, ctrlHeld, withKeys, type KeyContext } from '../../../shared/keys';
import { questions } from '../../../shared/questions';
import type { SlotId, SlotTool } from '../../frame/tool-slot';
import { TEXT } from '../../../shared/text';
import { frameStrips } from '../../model/model-workspace';
import { inField } from '../../typing';
import { formatLength, parseLength } from '../../units';
import { partHit } from '../../view/landing';
import { rowOf } from '../../view/part-rows';
import { commitEditsOrReport, type WorkspaceContext } from '../../workspaces';
import { noAnswer } from '../../core-log';
import { pickedFaces } from '../picked-faces';
import { sourcesById } from '../palette-panel';
import { VIEW_COLOURS, css } from '../../theme';

export type Px = readonly [number, number];

export const FITS_COLOR = VIEW_COLOURS.markFits;
export const REFUSED_COLOR = VIEW_COLOURS.marker;
export const PLAIN_COLOR = VIEW_COLOURS.outline;
const ORDER = 8;

// ------------------------------------------------------------------ drawing

const flat = (points: readonly api.Vec3[]): number[] => points.flatMap((p) => [p[0], p[1], p[2]]);

function geometry(positions: readonly number[]): THREE.BufferGeometry {
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(positions as number[], 3));
  return g;
}

const seeThrough = { depthTest: false, depthWrite: false, transparent: true } as const;

/** A line through `points`, closed with `loop`. */
export function lineObject(points: readonly api.Vec3[], color: number, loop = false): THREE.Object3D {
  const l = new (loop ? THREE.LineLoop : THREE.Line)(geometry(flat(points)), new THREE.LineBasicMaterial({ color, ...seeThrough }));
  l.renderOrder = ORDER + 1;
  return l;
}

export function dotsObject(points: readonly api.Vec3[], color: number): THREE.Object3D {
  const p = new THREE.Points(geometry(flat(points)), new THREE.PointsMaterial({ color, size: 7, sizeAttenuation: false, ...seeThrough }));
  p.renderOrder = ORDER + 2;
  return p;
}

function meshObject(g: THREE.BufferGeometry, color: number, opacity: number, map?: THREE.Texture): THREE.Object3D {
  const m = new THREE.Mesh(g, new THREE.MeshBasicMaterial({ color: map ? VIEW_COLOURS.light : color, opacity, side: THREE.DoubleSide, ...(map ? { map } : {}), ...seeThrough }));
  m.renderOrder = ORDER;
  return m;
}

/** A box by its corners (bottom left, bottom right, top right, top left): a faint fill, its edge and, with `label`, the words in it. */
export function boxObjects(c: readonly [api.Vec3, api.Vec3, api.Vec3, api.Vec3], color: number, label = ''): THREE.Object3D[] {
  const quad = (): THREE.BufferGeometry => {
    const g = geometry(flat([c[0], c[1], c[2], c[0], c[2], c[3]]));
    g.setAttribute('uv', new THREE.Float32BufferAttribute([0, 0, 1, 0, 1, 1, 0, 0, 1, 1, 0, 1], 2));
    return g;
  };
  const out = [meshObject(quad(), color, 0.2), lineObject(c, color, true)];
  const picture = label ? labelTexture(label, Math.hypot(...sub(c[1], c[0])) / Math.max(1e-6, Math.hypot(...sub(c[3], c[0])))) : null;
  if (picture) out.push(meshObject(quad(), color, 0.9, picture));
  return out;
}

/** The words drawn once on a canvas of the box's shape: where the mark reads and which way up, not its font. */
function labelTexture(words: string, aspect: number): THREE.Texture | null {
  if (typeof document === 'undefined') return null;
  const canvas = document.createElement('canvas');
  canvas.height = 64;
  canvas.width = Math.round(Math.min(1024, Math.max(64, 64 * aspect)));
  const g = canvas.getContext('2d');
  if (!g) return null;
  g.font = '600 44px sans-serif';
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  g.fillStyle = css(VIEW_COLOURS.light);
  g.fillText(words, canvas.width / 2, canvas.height / 2, canvas.width * 0.9);
  return new THREE.CanvasTexture(canvas);
}

/** The faces of `selections` filled, as the view draws their parts. */
export function faceObjects(on: { design: api.Design; companion: api.Companion }, selections: readonly api.UvSelection[], color: number, opacity = 0.35): THREE.Object3D[] {
  const out: number[] = [];
  for (const s of selections) {
    const a = questions.drawPart(on, s.part);
    if (!a) continue;
    const wanted = Array.isArray(s.faces) ? new Set(s.faces as number[]) : null;
    a.drawnToFace.forEach((f, t) => {
      if (!wanted || wanted.has(f)) for (let c = t * 9; c < t * 9 + 9; c++) out.push(a.position[c]!);
    });
  }
  return out.length ? [meshObject(geometry(out), color, opacity)] : [];
}

function empty(group: THREE.Group): void {
  for (const o of [...group.children]) {
    group.remove(o);
    const m = o as THREE.Mesh;
    m.geometry.dispose();
    const material = m.material as THREE.MeshBasicMaterial;
    material.map?.dispose();
    material.dispose();
  }
}

// ------------------------------------------------------------------ small vector work

export const sub = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const cross = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const dot = (a: api.Vec3, b: api.Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const unit = (a: api.Vec3): api.Vec3 => {
  const l = Math.hypot(...a) || 1;
  return [a[0] / l, a[1] / l, a[2] / l];
};
const along = (a: api.Vec3, d: api.Vec3, k: number): api.Vec3 => [a[0] + d[0] * k, a[1] + d[1] * k, a[2] + d[2] * k];

/** `up` turned by `deg` about `normal`, counterclockwise as seen from outside. */
export function turnedUp(up: api.Vec3, normal: api.Vec3, deg: number): api.Vec3 {
  const n = unit(normal), u = unit(up), r = (deg * Math.PI) / 180;
  const side = cross(n, u), d = dot(n, u);
  return [0, 1, 2].map((i) => u[i]! * Math.cos(r) + side[i]! * Math.sin(r) + n[i]! * d * (1 - Math.cos(r))) as unknown as api.Vec3;
}

/** The way up on a face facing `normal` when nothing says: the ship's up laid into the face, else forward. */
function levelUp(normal: api.Vec3): api.Vec3 {
  const n = unit(normal);
  const z: api.Vec3 = Math.abs(n[2]) > 0.99 ? [0, 1, 0] : [0, 0, 1];
  return unit(along(z, n, -dot(z, n)));
}

export interface Plane {
  readonly axis: 'x' | 'y' | 'z';
  readonly at: number;
}

/**
 * The mirror plane for what is put on part `part`: none with `mirror` false; its live symmetry plane when it has one;
 * with `mirror` true and none, the ship's middle (x = 0).
 */
export function mirrorFor(companion: api.Companion, part: number, mirror: boolean | null): Plane | undefined {
  if (mirror === false) return undefined;
  const live = companion.symmetry[String(part)];
  if (live) return { axis: live.axis, at: live.at };
  return mirror ? { axis: 'x', at: 0 } : undefined;
}

/** Whether a box lies across the plane: a mark there is its own mirror image's place. */
export const straddles = (corners: readonly api.Vec3[], p: Plane): boolean => {
  const k = 'xyz'.indexOf(p.axis);
  return corners.some((c) => c[k]! < p.at - 0.01) && corners.some((c) => c[k]! > p.at + 0.01);
};

/** `spec` on the other side of the plane, without a mirror of its own. */
export function mirroredSpec(spec: api.MarkSpec, p: Plane): api.MarkSpec {
  const k = 'xyz'.indexOf(p.axis);
  const flip = (v: api.Vec3, at: number): api.Vec3 => v.map((x, i) => (i === k ? 2 * at - x : x)) as unknown as api.Vec3;
  const rest: api.MarkSpec = { ...spec };
  delete (rest as { mirror?: unknown }).mirror;
  return { ...rest, at: flip(spec.at, p.at), ...(spec.normal ? { normal: flip(spec.normal, 0) } : {}), ...(spec.up ? { up: flip(spec.up, 0) } : {}) };
}

// ------------------------------------------------------------------ the shared tool

/** The tool that is on: one at a time. */
let current: ViewTool | null = null;

export abstract class ViewTool {
  protected group: THREE.Group | null = null;
  private frame: number | null = null;
  private offs: (() => void)[] = [];
  protected said = '';
  /** The last line this tool put in the status bar. */
  private hint = '';
  /** After a step its own message stays in the status bar until the pointer moves. */
  private quiet = false;
  private readonly told = new Set<() => void>();
  protected panel: HTMLElement | null = null;
  /** Its name in the tool slot. */
  protected abstract readonly slotId: SlotId;
  /** The tool as the slot has it, while it is on. */
  private open_: SlotTool | null = null;
  /** The pointer over the view, or null. */
  protected px: Px | null = null;
  protected snapOff = false;

  constructor(protected readonly ctx: WorkspaceContext) {}

  get active(): boolean {
    return this.group !== null;
  }

  onChange(fn: () => void): () => void {
    this.told.add(fn);
    return () => void this.told.delete(fn);
  }

  /** Draws what is at `this.px` now. */
  protected abstract update(): void;
  /** A click: true when the tool took it. */
  protected abstract click(px: Px, shift: boolean): boolean;
  /** The option panel's rows. */
  protected abstract rows(): HTMLElement[];
  /** A key of the tool's own: true when it took it. */
  protected key(_e: KeyboardEvent): boolean {
    return false;
  }
  /** Esc: true when something inside the tool was dropped, so the tool stays. */
  protected escape(): boolean {
    return false;
  }
  protected wheelNotch(_up: boolean): void {}
  protected dragging(): NonNullable<Parameters<WorkspaceContext['view']['toolPointer']['wait']>[0]>['drag'] {
    return undefined;
  }
  /** The tool was put down: what it holds besides the view goes too. */
  protected dropped(): void {}

  start(): void {
    if (this.active) return;
    current?.putDown();
    // Another tool's options go first: closing it can end what the pointer waits for.
    this.ctx.slot.close();
    current = this;
    const view = this.ctx.view;
    this.group = new THREE.Group();
    this.group.name = 'surface tool';
    view.scene.overlays.add(this.group);
    const drag = this.dragging();
    view.toolPointer.wait({
      click: (px) => this.click(px, false),
      shiftClick: (px) => this.click(px, true),
      hover: (px) => this.at(px),
      left: () => this.at(null),
      off: () => this.putDown(true),
      ...(drag ? { drag } : {}),
    });
    const key = (e: Event): void => this.pressed(e as KeyboardEvent);
    const wheel = (e: Event): void => {
      const w = e as WheelEvent;
      // Shift makes some mice turn sideways, so either axis counts.
      const d = w.deltaY || w.deltaX;
      if (!w.shiftKey || !d) return;
      w.preventDefault();
      w.stopPropagation();
      this.wheelNotch(d < 0);
    };
    window.addEventListener('keydown', key, { capture: true });
    view.element.addEventListener('wheel', wheel, { capture: true, passive: false });
    // Another button of the tool shelf is another tool.
    const shelf = frameStrips()?.shelf;
    const other = (e: Event): void => {
      if (!(e.target as Element).closest?.('[data-sheet-tool], .shelf-grip')) this.putDown();
    };
    shelf?.addEventListener('click', other);
    const host = this.ctx.session.host;
    this.offs = [
      () => window.removeEventListener('keydown', key, { capture: true }),
      () => view.element.removeEventListener('wheel', wheel, { capture: true }),
      () => shelf?.removeEventListener('click', other),
      host.onChange((_e, by) => (by === 'claude' ? this.putDown() : this.refresh())),
      this.ctx.session.onState(() => {
        if (this.ctx.session.host !== host) this.putDown();
      }),
      this.ctx.selection.onChange(() => this.refresh()),
    ];
    // Its options, in the page's place for a running tool's. Esc is the tool's own (pressed).
    const panel = (this.panel = document.createElement('div'));
    panel.className = 'surface-tool';
    this.refill();
    this.open_ = { element: panel, back: 'own', dispose: () => this.putDown() };
    this.ctx.slot.open(this.slotId, this.open_);
    this.notify();
  }

  /** `taken`: another wait has the view's presses already. */
  putDown(taken = false): void {
    const group = this.group;
    if (!group) return;
    this.group = null;
    if (current === this) current = null;
    for (const off of this.offs) off();
    this.offs = [];
    if (this.frame !== null) cancelAnimationFrame(this.frame);
    this.frame = null;
    empty(group);
    group.removeFromParent();
    this.panel = null;
    const { open_ } = this;
    this.open_ = null;
    this.ctx.slot.closeOf(open_);
    this.px = null;
    this.dropped();
    if (!taken) this.ctx.view.toolPointer.wait(null);
    this.say('');
    // A step's commit forgets what was said, with the hint still in the status bar.
    this.ctx.status.swap?.(this.hint, '');
    this.ctx.view.viewport.invalidate();
    this.notify();
  }

  /** The pointer moved: asked once a frame however fast it goes, so questions never pile up. */
  protected at(px: Px | null): void {
    this.px = px;
    if (px) this.quiet = false;
    this.soon();
  }

  protected soon(): void {
    if (!this.active || this.frame !== null) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = null;
      if (this.active) this.update();
    });
  }

  /** The panel filled again and the view drawn again: an option, the design or the pick changed. */
  protected refresh(): void {
    if (!this.active) return;
    this.refill();
    this.soon();
  }

  /** A field being typed in keeps its words and the keys: the panel is filled anew by a step or a pick made elsewhere too. */
  protected refill(): void {
    const panel = this.panel;
    if (!panel) return;
    refilled(panel, () => this.rows());
  }

  protected draw(objects: readonly THREE.Object3D[]): void {
    if (!this.group) return;
    empty(this.group);
    if (objects.length) this.group.add(...objects);
    this.ctx.view.viewport.invalidate();
  }

  /** The status bar, written only when the line changes. */
  protected say(text: string, kind: 'plain' | 'problem' = 'plain'): void {
    if (text === this.said || (this.quiet && text)) return;
    this.said = text;
    if (text) this.hint = text;
    this.ctx.status(text, kind);
  }

  protected failed(err: unknown): void {
    this.said = '';
    this.say(err instanceof Error ? err.message : String(err), 'problem');
  }

  /** The part's face under `px`, or null. */
  protected hitAt(px: Px): ReturnType<typeof partHit> {
    const v = this.ctx.view;
    return partHit(v.scene, v.viewport.ray(px), v.shown.snapSkip());
  }

  protected on(): { design: api.Design; companion: api.Companion } {
    const h = this.ctx.session.host;
    return { design: h.design, companion: h.companion };
  }

  /** One step. The message of a refusal goes to the status bar. */
  protected async commit(label: string, edit: () => api.Edit): Promise<boolean> {
    this.said = '';
    this.quiet = true;
    try {
      return (await commitEditsOrReport(this.ctx.session.host, label, [edit()], this.ctx.status)) === null;
    } catch (err) {
      this.failed(err);
      return false;
    }
  }

  private pressed(e: KeyboardEvent): void {
    // Play, a walk and a dialog have every key; so has a field, but for the Esc of one of the tool's own.
    if (document.body.hasAttribute('data-preview') || this.ctx.view.element.dataset.walking || document.querySelector('dialog:modal')) return;
    if (inField(e) && !this.panel?.contains(e.target as Node)) return;
    this.snapOff = ctrlHeld(e);
    if (e.code === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      if (!this.escape()) this.putDown();
      return;
    }
    if (inField(e)) return;
    if (this.key(e)) {
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    const contexts: KeyContext[] = [this.ctx.view.mode, 'window'];
    const action = actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, contexts, this.ctx.keymap());
    if (action?.startsWith('tool.')) this.putDown();
  }

  private notify(): void {
    for (const fn of [...this.told]) fn();
  }
}

// ------------------------------------------------------------------ panel rows

export function row(label: string, input: HTMLElement, tip = ''): HTMLElement {
  const r = document.createElement('label');
  r.className = 'fm-row';
  r.title = tip;
  const span = document.createElement('span');
  span.textContent = label;
  r.append(span, input);
  return r;
}

export function note(text: string): HTMLElement {
  const el = document.createElement('div');
  el.className = 'fm-note';
  el.textContent = text;
  return el;
}

export function textField(name: string, value: string, set: (v: string) => void): HTMLInputElement {
  const i = document.createElement('input');
  i.type = 'text';
  i.dataset.field = name;
  i.value = value;
  const take = (): void => {
    if (i.dataset.gone) return;
    delete i.dataset.typed;
    set(i.value);
  };
  i.addEventListener('input', () => void (i.dataset.typed = 'yes'));
  i.addEventListener('change', take);
  // Words put back by a refill make no change event of their own when the field is left.
  i.addEventListener('blur', () => void (i.dataset.typed && take()));
  return i;
}

/** The field in `el` that has the keys and words nobody has taken yet. */
export function typedIn(el: HTMLElement): HTMLInputElement | null {
  const a = document.activeElement as HTMLInputElement | null;
  return a && el.contains(a) && a.dataset.typed ? a : null;
}

/** Fills `el` with `rows` made anew: the field being typed in, a textField, keeps its words and the keys. */
export function refilled(el: HTMLElement, rows: () => HTMLElement[]): void {
  const a = typedIn(el);
  const typed = a && { field: a.dataset.field, value: a.value, from: a.selectionStart, to: a.selectionEnd };
  // Taken out of the page it may say that it was left, which would take its half of a word.
  if (a) a.dataset.gone = 'yes';
  el.replaceChildren(...rows());
  const b = typed && [...el.querySelectorAll<HTMLInputElement>('[data-field]')].find((x) => x.dataset.field === typed.field);
  if (!b) return;
  b.value = typed.value;
  b.dataset.typed = 'yes';
  b.focus({ preventScroll: true });
  b.setSelectionRange(typed.from, typed.to);
}

export function colorField(value: string, set: (v: string) => void): HTMLInputElement {
  const i = document.createElement('input');
  i.type = 'color';
  i.dataset.field = 'color';
  i.value = value.toLowerCase();
  i.addEventListener('change', () => set(i.value));
  return i;
}

export function checkField(name: string, on: boolean, set: (v: boolean) => void): HTMLInputElement {
  const i = document.createElement('input');
  i.type = 'checkbox';
  i.dataset.field = name;
  i.checked = on;
  i.addEventListener('change', () => set(i.checked));
  return i;
}

export function selectField(name: string, value: string, options: readonly (readonly [string, string])[], set: (v: string) => void): HTMLSelectElement {
  const s = document.createElement('select');
  s.dataset.field = name;
  for (const [v, text] of options) {
    const o = document.createElement('option');
    o.value = v;
    o.textContent = text;
    s.append(o);
  }
  s.value = value;
  s.addEventListener('change', () => set(s.value));
  return s;
}

export function button(text: string, run: () => void, tip = ''): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.textContent = text;
  b.title = tip;
  b.addEventListener('click', run);
  return b;
}

export const rgbOf = (hex: string): [number, number, number] => [1, 3, 5].map((k) => parseInt(hex.slice(k, k + 2), 16)) as [number, number, number];

// ------------------------------------------------------------------ the Mark tool

export type MarkShows = 'text' | 'picture' | 'decal' | 'name';
type NameType = keyof typeof TEXT.surface.marks.names;

export interface MarkOptions {
  shows: MarkShows;
  text: string;
  font: api.FontName;
  texture: string;
  heightFt: number;
  color: string;
  turnDeg: number;
  /** Null follows the part's live symmetry. */
  mirror: boolean | null;
  bends: boolean;
  room: boolean;
  name: NameType;
}

/** The options, kept while the window is open. */
const kept: MarkOptions = { shows: 'text', text: '', font: 'sans', texture: '', heightFt: 1, color: css(VIEW_COLOURS.light), turnDeg: 0, mirror: null, bends: false, room: false, name: 'ShipName' };

export interface Spot {
  readonly spec: api.MarkSpec;
  readonly spot: api.MarkSpot;
  /** Null: it goes in. */
  readonly why: string | null;
  readonly fitsFt: number | null;
  readonly faces: readonly api.UvSelection[];
  readonly other: readonly api.Vec3[] | null;
}

/**
 * What markSpot says of `base` (which has no up and no mirror) on part `part`, turned and mirrored as the options say.
 * The hover and the click both come here, and the click's edit gets the very spec that was asked about.
 */
export function spotOf(on: { design: api.Design; companion: api.Companion }, base: api.MarkSpec, part: number, o: Pick<MarkOptions, 'turnDeg' | 'mirror'>): Spot {
  const t = TEXT.surface.marks;
  let spec = base;
  let spot = api.markSpot(on.design, on.companion, spec);
  if (o.turnDeg % 360) {
    spec = { ...spec, up: turnedUp(sub(spot.corners[3], spot.corners[0]), spec.normal!, o.turnDeg) };
    spot = api.markSpot(on.design, on.companion, spec);
  }
  let why: string | null = spot.why ? t.why[spot.why] : null;
  let fitsFt = spot.fitsFt;
  let faces = spot.faces;
  let other: readonly api.Vec3[] | null = null;
  const plane = mirrorFor(on.companion, part, o.mirror);
  if (plane && !straddles(spot.corners, plane)) {
    spec = { ...spec, mirror: plane };
    const there = api.markSpot(on.design, on.companion, mirroredSpec(spec, plane));
    other = there.corners;
    if (!why && there.why) {
      why = t.otherSide(t.why[there.why]);
      fitsFt = there.fitsFt;
      faces = there.faces;
    }
  }
  return { spec, spot, why, fitsFt, faces, other };
}

/** The source pictures of the open design's textures, by id: core has none of a picture that no face shows yet. */
const sourcesOf = (ctx: WorkspaceContext): Promise<Record<string, Uint8Array>> =>
  sourcesById({ host: () => ctx.session.host, readSources: (files) => window.drydock.textureSources(files) });

/** What of a PNG says its size. */
const HEAD_BYTES = 64;

/**
 * The size in px of what texture `t` shows: its layers', its piece's of a shared sheet, its slot's, or its file's, by the
 * list's own bytes or `head`, the first ones of the file. Null when none says it.
 */
export function pictureSize(design: api.Design, entry: api.SurfaceEntry, t: api.SurfaceTexture, head: Uint8Array | null): readonly [number, number] | null {
  const layers = 'stack' in t.source ? entry.stacks?.[t.source.stack]?.size : undefined;
  if (layers) return layers;
  if (t.place) return t.place.rect ? [t.place.rect[2], t.place.rect[3]] : api.imageSizeOf(design, t.place.slot);
  const own = 'file' in t.source ? entry.unsaved?.[t.source.file] : undefined;
  const png = own ? Uint8Array.from(atob(own.slice(0, HEAD_BYTES)), (c) => c.charCodeAt(0)) : head;
  return png ? api.pngSize(png) : null;
}

export class MarkTool extends ViewTool {
  protected readonly slotId = 'surface.mark';
  readonly options = kept;
  /** The faces picked in the view, for Place on picked faces: the Surface tab's own pick across parts when it gives it. */
  faces: () => readonly api.UvSelection[] = () => pickedFaces(this.ctx);
  /** The source pictures, for the edits. */
  sources: () => Promise<Record<string, Uint8Array>> = () => sourcesOf(this.ctx);
  private busy = false;
  /** The first bytes of the chosen picture's file, where nothing of the design says its size; `head` is undefined until they are read. */
  private file: { readonly host: unknown; readonly texture: string; readonly name: string; head?: Uint8Array | null } | null = null;
  private fits: HTMLElement | null = null;
  /** The flat places for `roomKey`, asked anew only when what they depend on changes. */
  private room: readonly api.UvSelection[] = [];
  private roomKey = '';

  /** Sets options and turns the tool on. */
  open(o: Partial<MarkOptions> = {}): void {
    Object.assign(this.options, o);
    if (this.active) this.refresh();
    else this.start();
  }

  private set(o: Partial<MarkOptions>): void {
    Object.assign(this.options, o);
    // The panel is filled again only when rows or a figure it shows change: a field being left must not go from under the
    // next click.
    if ('shows' in o || 'heightFt' in o || 'turnDeg' in o) this.refresh();
    else this.soon();
  }

  private pictures(): readonly { id: string; name: string }[] {
    const { design, companion } = this.on();
    return api.surfaceOf(design, companion).textures.filter((x) => !x.repeats);
  }

  private markAt(part: number): boolean {
    return this.ctx.session.host.companion.surface?.marks?.[String(part)] !== undefined;
  }

  /** The height of what is shown, over its width: for a decal or a name, which core is not asked about. */
  private size(): readonly [number, number] {
    const o = this.options;
    if (o.shows === 'name') return [o.heightFt * (o.name === 'EmpireFlag' ? 1 : 6), o.heightFt];
    const { design, companion } = this.on();
    const entry = api.surfaceOf(design, companion);
    const t = entry.textures.find((x) => x.id === o.texture);
    const size = t ? pictureSize(design, entry, t, this.file?.head ?? null) : null;
    return [o.heightFt * (size ? size[0] / size[1] : 1), o.heightFt];
  }

  /** Whether the chosen picture's size is known, or known to be nowhere. Its file is read once, and the view drawn again then. */
  private sized(): boolean {
    const o = this.options;
    if (o.shows !== 'picture' && o.shows !== 'decal') return true;
    const { design, companion } = this.on();
    const host = this.ctx.session.host;
    const entry = api.surfaceOf(design, companion);
    const t = entry.textures.find((x) => x.id === o.texture);
    if (!t || t.place || !('file' in t.source) || entry.unsaved?.[t.source.file]) {
      this.file = null;
      return true;
    }
    const was = this.file;
    if (was && was.host === host && was.texture === t.id && was.name === t.source.file) return was.head !== undefined;
    const mine: NonNullable<MarkTool['file']> = { host, texture: t.id, name: t.source.file };
    this.file = mine;
    const read = (head: Uint8Array | null): void => {
      mine.head = head;
      this.soon();
    };
    this.sources().then(
      (all) => read(all[mine.texture]?.slice(0, HEAD_BYTES) ?? null),
      (err: unknown) => {
        noAnswer('the source pictures', err);
        read(null);
      },
    );
    return false;
  }

  private base(hit: { point: api.Vec3; normal: api.Vec3 }): api.MarkSpec {
    const o = this.options;
    const head = o.shows === 'picture' ? this.file?.head : null;
    return {
      what: o.shows === 'text' ? { text: o.text, font: o.font } : { texture: o.texture },
      at: hit.point,
      normal: hit.normal,
      heightFt: o.heightFt,
      ...(o.shows === 'text' ? { color: rgbOf(o.color) } : {}),
      ...(o.bends ? { overBends: true } : {}),
      // Its size is all that the questions ask of it; the edit gets the whole picture.
      ...(head ? { sources: { [o.texture]: head } } : {}),
    };
  }

  /** The box of a decal or a name at a hit, its bottom left first, as it reads. */
  private plainBox(hit: { point: api.Vec3; normal: api.Vec3 }): { corners: [api.Vec3, api.Vec3, api.Vec3, api.Vec3]; up: api.Vec3; sizeFt: readonly [number, number] } {
    const sizeFt = this.size();
    const up = turnedUp(levelUp(hit.normal), hit.normal, this.options.turnDeg);
    const right = unit(cross(up, hit.normal));
    const at = along(hit.point, unit(hit.normal), 0.05);
    const corner = (x: number, y: number): api.Vec3 => along(along(at, right, (x * sizeFt[0]) / 2), up, (y * sizeFt[1]) / 2);
    return { corners: [corner(-1, -1), corner(1, -1), corner(1, 1), corner(-1, 1)], up, sizeFt };
  }

  /** Why nothing can be placed yet, or null. */
  private missing(): string | null {
    const o = this.options, t = TEXT.surface.marks;
    if (o.shows === 'text') return o.text.trim() ? null : t.typeFirst;
    if (o.shows === 'name') return null;
    return this.pictures().some((p) => p.id === o.texture) ? null : t.choosePicture;
  }

  protected update(): void {
    const t = TEXT.surface.marks;
    this.showFits(null);
    const hit = this.px ? this.hitAt(this.px) : null;
    if (!hit) {
      this.draw([]);
      if (this.px) this.say(this.missing() ?? withKeys(t.markHint, this.ctx.keymap()));
      return;
    }
    try {
      if (this.markAt(hit.part)) {
        this.draw(faceObjects(this.on(), [{ part: hit.part, faces: 'all' }], PLAIN_COLOR));
        return this.say(t.pickHint);
      }
      const missing = this.missing();
      if (missing) {
        this.draw([]);
        return this.say(missing);
      }
      if (!this.sized()) return this.draw([]);
      const o = this.options;
      if (o.shows === 'name' || o.shows === 'decal') {
        this.draw(boxObjects(this.plainBox(hit).corners, PLAIN_COLOR, o.shows === 'name' ? t.names[o.name] : ''));
        return this.say(o.shows === 'name' ? t.nameNote : withKeys(t.markHint, this.ctx.keymap()));
      }
      const r = spotOf(this.on(), this.base(hit), hit.part, o);
      const color = r.why ? REFUSED_COLOR : FITS_COLOR;
      this.draw([
        ...this.roomObjects(r.spec),
        ...boxObjects(r.spot.corners, color, o.shows === 'text' ? o.text : ''),
        ...(r.other ? [lineObject(r.other, color, true)] : []),
        ...(r.why ? faceObjects(this.on(), r.faces, REFUSED_COLOR) : []),
      ]);
      if (r.why) {
        this.showFits(r.fitsFt);
        const units = this.ctx.units();
        const size = r.fitsFt === null ? t.noHeight : t.fits(formatLength(r.fitsFt, units));
        this.say([r.why, size, r.spot.why === 'bent' && !o.bends ? t.tryBends : ''].filter(Boolean).join(' '), 'problem');
      } else {
        const stretch = o.bends && r.spot.stretch > 1.0005 ? t.stretch(((r.spot.stretch - 1) * 100).toFixed(1)) : '';
        this.say([stretch, r.spot.over ? t.over(r.spot.over) : ''].filter(Boolean).join(' ') || withKeys(t.markHint, this.ctx.keymap()));
      }
    } catch (err) {
      this.draw([]);
      this.failed(err);
    }
  }

  private roomObjects(spec: api.MarkSpec): THREE.Object3D[] {
    if (!this.options.room) return [];
    const key = JSON.stringify([this.ctx.session.host.mark, spec.what, spec.heightFt, spec.overBends, spec.normal!.map((x) => Math.round(x * 5))]);
    if (key !== this.roomKey) {
      this.roomKey = key;
      this.room = api.flatAreas(this.on().design, this.on().companion, spec);
    }
    return faceObjects(this.on(), this.room, FITS_COLOR, 0.15);
  }

  /** The "Use that height" button, kept while the pointer goes to the panel. */
  private showFits(ft: number | null): void {
    if (!this.fits || (ft === null && this.px === null)) return;
    this.fits.replaceChildren(...(ft === null ? [] : [button(TEXT.surface.marks.useHeight(formatLength(ft, this.ctx.units())), () => this.set({ heightFt: ft }))]));
  }

  protected click(px: Px, shift: boolean): boolean {
    const t = TEXT.surface.marks;
    if (this.busy) return true;
    const hit = this.hitAt(px);
    if (!hit) return false;
    if (!shift && this.markAt(hit.part)) {
      this.ctx.selection.set([hit.part], true);
      return true;
    }
    const missing = this.missing();
    if (missing) {
      this.say(missing, 'problem');
      return true;
    }
    // Its picture is still being read: the box comes in a moment.
    if (!this.sized()) return true;
    const o = this.options;
    try {
      if (o.shows === 'name') {
        const at = along(hit.point, unit(hit.normal), 0.03);
        const geom = { at, facing: hit.normal, size: this.size(), up: this.plainBox(hit).up };
        void this.place(t.steps.name, () => api.addPartOfType(o.name, geom));
      } else if (o.shows === 'decal') {
        const b = this.plainBox(hit);
        void this.place(t.steps.decal, (sources) => api.placeDecal(o.texture, { at: hit.point, normal: hit.normal, up: b.up, sizeFt: b.sizeFt }, { sources }));
      } else {
        const r = spotOf(this.on(), this.base(hit), hit.part, o);
        if (r.why) {
          this.px = px;
          this.update();
        } else void this.place(t.steps.mark, (sources) => api.addMark({ ...r.spec, sources }));
      }
    } catch (err) {
      this.failed(err);
    }
    return true;
  }

  private async place(label: string, edit: (sources: Record<string, Uint8Array>) => api.Edit): Promise<void> {
    this.busy = true;
    const host = this.ctx.session.host;
    try {
      let sources: Record<string, Uint8Array> = {};
      try {
        // A name from the game shows no texture of the list.
        if (this.options.shows !== 'name') sources = await this.sources();
      } catch (err) {
        noAnswer('the source pictures', err);
      }
      if (this.ctx.session.host === host) await this.commit(label, () => edit(sources));
    } finally {
      this.busy = false;
    }
  }

  protected override wheelNotch(up: boolean): void {
    this.set({ heightFt: Math.min(1000, Math.max(0.001, Number((this.options.heightFt * (up ? 1.1 : 1 / 1.1)).toPrecision(4)))) });
  }

  protected override key(e: KeyboardEvent): boolean {
    if (actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, ['window'], this.ctx.keymap()) !== 'transform.rotate') return false;
    this.set({ turnDeg: (this.options.turnDeg + 90) % 360 });
    return true;
  }

  protected rows(): HTMLElement[] {
    const t = TEXT.surface.marks;
    const o = this.options;
    const units = this.ctx.units();
    const title = document.createElement('div');
    title.className = 'fm-title';
    title.textContent = t.markTool;
    const out: HTMLElement[] = [title, row(t.what, selectField('shows', o.shows, Object.entries(t.whats), (v) => this.set({ shows: v as MarkShows })))];
    if (o.shows === 'text') {
      const fonts: [string, string][] = [['sans', t.fonts.sans], ['lcars', t.fonts.lcars]];
      const files = api.fontFiles(this.ctx.session.host.companion);
      for (const f of files) fonts.push([f.sha256, f.file]);
      out.push(
        row(t.text, textField('text', o.text, (v) => this.set({ text: v }))),
        row(t.font, selectField('font', typeof o.font === 'string' ? o.font : o.font.sha256, fonts, (v) => this.set({ font: v === 'sans' || v === 'lcars' ? v : files.find((f) => f.sha256 === v)! }))),
      );
    } else if (o.shows === 'name') {
      out.push(row(t.what, selectField('name', o.name, Object.entries(t.names), (v) => this.set({ name: v as NameType }))), note(t.nameNote));
    } else {
      const pictures = this.pictures();
      if (!pictures.some((p) => p.id === o.texture)) o.texture = pictures[0]?.id ?? '';
      out.push(pictures.length ? row(t.picture, selectField('texture', o.texture, pictures.map((p) => [p.id, p.name] as const), (v) => this.set({ texture: v }))) : note(t.noPictures));
    }
    const height = textField('height', formatLength(o.heightFt, units), (v) => {
      const ft = parseLength(v, units);
      this.set(ft !== null && ft > 0 ? { heightFt: ft } : {});
    });
    out.push(row(t.height, height));
    if (o.shows === 'text') out.push(row(t.color, colorField(o.color, (v) => this.set({ color: v }))));
    out.push(row(t.turn, textField('turn', String(o.turnDeg), (v) => this.set(Number.isFinite(Number(v)) ? { turnDeg: Number(v) % 360 } : {}))));
    if (o.shows === 'text' || o.shows === 'picture') {
      const part = this.ctx.selection.ids[0];
      const on = o.mirror ?? (part !== undefined && this.ctx.session.host.companion.symmetry[String(part)] !== undefined);
      out.push(
        row(t.mirror, checkField('mirror', on, (v) => this.set({ mirror: v })), t.mirrorTip),
        row(t.bends, checkField('bends', o.bends, (v) => this.set({ bends: v })), t.bendsTip),
        row(t.room, checkField('room', o.room, (v) => this.set({ room: v })), t.roomTip),
      );
    }
    if (o.shows === 'decal') {
      out.push(
        button(t.onPicked, () => {
          const faces = this.faces();
          if (faces.length && !this.missing()) void this.place(t.steps.decal, (sources) => api.placeDecal(o.texture, { faces }, { sources }));
        }),
      );
    }
    this.fits = document.createElement('div');
    out.push(this.fits);
    return out;
  }
}

// ------------------------------------------------------------------ the Sheet group: what lies on the picked parts, and the picked mark

/** The marks and panel lines among `ids`. */
export function sheetParts(c: api.Companion, ids: readonly number[]): { marks: number[]; lines: number[] } {
  const all = [...new Set(ids)];
  return {
    marks: all.filter((id) => c.surface?.marks?.[String(id)] !== undefined),
    lines: all.filter((id) => c.surface?.lines?.[String(id)] !== undefined),
  };
}

/** A mark's lettering, when its picture is a text layer. */
function markText(entry: api.SurfaceEntry, texture: string): api.TextRecipe | null {
  const t = entry.textures.find((x) => x.id === texture);
  if (!t || !('stack' in t.source)) return null;
  return entry.stacks?.[t.source.stack]?.layers.find((l) => l.text)?.text ?? null;
}

/** The list of what lies on the picked parts, and the picked mark's text, font, height and color. */
export function markRows(ctx: WorkspaceContext): HTMLElement[] {
  const t = TEXT.surface.marks;
  const { design, companion } = ctx.session.host;
  const picked = ctx.selection.ids;
  const on = sheetParts(companion, [...picked, ...ctx.selection.lines]);
  const out: HTMLElement[] = [];
  const single = picked.length === 1 ? picked[0]! : null;
  if (single === null || (!on.marks.includes(single) && !on.lines.includes(single))) {
    if (!on.marks.length && !on.lines.length) return out;
    out.push(note(t.onHull));
    const entry = api.surfaceOf(design, companion);
    for (const id of on.marks) {
      const m = companion.surface!.marks![String(id)]!;
      const name = markText(entry, m.texture)?.text ?? entry.textures.find((x) => x.id === m.texture)?.name ?? String(id);
      out.push(button(t.markRow(name), () => ctx.selection.set([id], true)));
    }
    for (const id of on.lines) out.push(button(t.linesRow(companion.surface!.lines![String(id)]!.lines.length), () => ctx.selection.set([id], true)));
    return out;
  }
  const mark = companion.surface?.marks?.[String(single)];
  if (!mark || !rowOf(design, single)) return out;
  const units = ctx.units();
  const entry = api.surfaceOf(design, companion);
  const recipe = markText(entry, mark.texture);
  const change = async (patch: api.MarkPatch): Promise<void> => {
    const host = ctx.session.host;
    let sources: Record<string, Uint8Array> = {};
    try {
      // New lettering may need the palette packed for its sheet, and then from the pictures' own files.
      if (patch.text !== undefined || patch.font !== undefined) sources = await sourcesOf(ctx);
    } catch (err) {
      noAnswer('the source pictures', err);
    }
    if (ctx.session.host === host) await commitEditsOrReport(host, t.steps.setMark, [api.setMark(single, { ...patch, sources })], ctx.status);
  };
  out.push(note(t.picked));
  if (recipe) {
    const files = api.fontFiles(companion);
    const fonts: [string, string][] = [['sans', t.fonts.sans], ['lcars', t.fonts.lcars], ...files.map((f): [string, string] => [f.sha256, f.file])];
    out.push(
      row(t.text, textField('mark-text', recipe.text, (v) => void change({ text: v }))),
      row(t.font, selectField('mark-font', typeof recipe.font === 'string' ? recipe.font : recipe.font.sha256, fonts, (v) => void change({ font: v === 'sans' || v === 'lcars' ? v : files.find((f) => f.sha256 === v)! }))),
    );
  }
  out.push(
    row(t.height, textField('mark-height', formatLength(mark.capFt, units), (v) => {
      const ft = parseLength(v, units);
      if (ft !== null && ft > 0) void change({ heightFt: ft });
    })),
  );
  const paint = questions.finishValues({ design, companion }, [{ part: single, faces: 'all' }]).paint;
  out.push(row(t.color, colorField(typeof paint === 'string' && paint.startsWith('#') ? paint : css(VIEW_COLOURS.light), (v) => void change({ color: rgbOf(v) }))));
  return out;
}
