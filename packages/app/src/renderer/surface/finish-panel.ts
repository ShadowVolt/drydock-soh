// SPDX-License-Identifier: MIT
// The Surface workspace's finish panel (design 2026-12-14 §5.3): a row for each field the game stores on a face or its
// corners (AuScFace and AuScPoint, OpenShoresMain@1c4a45c src/lib/math/auscface.h:399-405, 1418-1441), named in plain
// words: the texture and how it is laid, paint (its color, how much of it covers the texture, or none; its own color or
// a theme color), opacity, polish (shine and reflectivity), self-illumination, the corners' glow, and the ship system
// the faces are tied to with its effect layout, intensity and preview; then the named looks. A field whose value
// differs across the picked faces reads "mixed"; touching it sets it on all of them. Every change is one undo step
// (setFinish, setCornerGlow, setEffectIntensity, tieToSystem, setEffectUV, applyLook or applyTexture); a slider is one
// step at its release, as a transform commits at its release. A fade keeps the value it started from (fade-memory.ts),
// so its end, its kind and None can change after it is on the faces. The eyedropper's reading shows in the From face row,
// and Apply to picked puts it on the picked faces as one step. The preview buttons set the view's effect state, never
// the design.
//
// Prior art: property inspectors that show "mixed" for a multi-selection and set every selected item on a change
// (Blender's multi-object properties with Alt, Figma's mixed values); copy and paste of a material; Blender's eyedropper.
import * as api from '@drydock-soh/core/api';
import { PART_FLAGS, type FinishValues, type Mixed } from '@drydock-soh/core-rs';
import type { Units } from '../../shared/ipc';
import { questions } from '../../shared/questions';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import type { StatusFn } from '../status-message';
import { formatLength, parseLength } from '../units';
import { commitEditsOrReport, type WorkspaceContext } from '../workspaces';
import { labelOf } from '../view/picking';
import { hexOf, runSurfaceFace, type SurfaceFaceId } from '../model/edit-menus';
import { el, FinishRows } from './finish-rows';
import { freeColorName, swatches } from './paint/colors-panel';
import { faceUvMarks, type FaceUvMarks } from './face-uv-marks';
import { FadeMemory, type FadeKind, type FadePlace, type FadeValue, type FadeWhat, type SentFade } from './fade-memory';
import { proportionsLine, sourcesById } from './palette-panel';
import { linkedEdits, linkedFaces, linkedParts } from './linked-paint';
import { pickedBox, pickedMeshes } from './picked-meshes';
import { letGo, previewEdit } from './uv-transform';
import { noAnswer } from '../core-log';
import { noteMapped, stripsOn } from './sheets/strips';

/** What the panel needs of the window; the page's own by default, a test's stand-ins otherwise. */
export interface FinishDeps {
  host(): DocumentHost;
  status: StatusFn;
  units(): Units;
  /** Calls `fn` when the window's unit changes; answers the function that stops it. Left out, the panel isn't told. */
  onUnits?(fn: () => void): () => void;
  /** The files named, read from the design's textures folder in one call (bridge.textureSources). */
  readSources(files: readonly string[]): Promise<Record<string, Uint8Array>>;
  /** Sets the view's effect state (the preview buttons, as the header's). */
  setPreview(s: api.EffectState): void;
  /** The view's effect state now, for the preview buttons; left out, Live (none of them on). */
  effectState?(): api.EffectState;
  /** The corners picked in edit mode's points mode, in feet; none when there are none (Glow and Intensity at picked corners). */
  pickedCorners?(): api.Vec3[];
  /** Draws part `part` as design `d` would leave it while a slider moves; null puts it back. The view's state preview by default. */
  scenePreview?(part: number, d: api.Design | null): void;
}

/** What the eyedropper read from one face: its texture (an id of the list, or none) and its face fields. */
export interface FaceRead {
  texture: string | null;
  textureName: string;
  finish: api.FinishPatch;
  /** How it lies on a strip of its texture, by the strip's name; left out for a face on none. */
  strip?: { readonly name: string; readonly placed: api.Placement };
}

/** The numbered systems, whose effect follows a station's (core's tieToSystem). */
const NUMBERED = { ftl: { first: 1, count: 4, types: ['StationEngineer', 'ConsoleEngineer'] }, transporter: { first: 10, count: 10, types: ['StationTransporter', 'ConsoleTransporter'] }, weapon: { first: 20, count: 10, types: ['StationFireControl', 'ConsoleFireControl'] } } as const;
/** The systems with one effect each, by number (core's SYSTEMS). */
const ONE: Readonly<Record<string, number>> = { lifeSupport: 5, maneuver: 6, powerPlant: 7, sensor: 8, shield: 9, capacitor: 30 };
const SYSTEM_ORDER: readonly api.SystemName[] = ['ftl', 'lifeSupport', 'maneuver', 'powerPlant', 'sensor', 'shield', 'transporter', 'weapon', 'capacitor'];

/** The system effect number `e` belongs to, or null for none or one past the game's. */
export function systemOf(e: number): api.SystemName | null {
  for (const [k, n] of Object.entries(NUMBERED)) if (e >= n.first && e < n.first + n.count) return k as api.SystemName;
  for (const [k, n] of Object.entries(ONE)) if (n === e) return k as api.SystemName;
  return null;
}

/**
 * The ship's stations (and consoles) that run numbered system `s`, as [id, type name, the effect number faces tied
 * through it get], by id. The number is core's effectFor's: the system's first effect plus the station's WhichEffect
 * (its `effect` setting, 0 when it has none).
 */
export function stationsFor(d: api.Design, s: keyof typeof NUMBERED): [number, string, number][] {
  const types = NUMBERED[s].types.map((n) => (api.PART_TYPES as Record<string, number>)[n]);
  const t = questions.partTable({ design: d, companion: api.EMPTY_COMPANION });
  const out: [number, string, number][] = [];
  t.id.forEach((id, i) => {
    if (!(t.flags[i]! & PART_FLAGS.held) || !types.includes(t.type[i]!)) return;
    const which = api.readSettings(api.getPart(d, id)!).effect;
    out.push([id, api.partTypeName(t.type[i]!), NUMBERED[s].first + (typeof which === 'number' ? which : 0)]);
  });
  return out
    .sort((a, b) => a[0] - b[0]);
}

/** A station part's type name in words for its option: "StationFireControl" reads "Fire Control", "ConsoleEngineer" "Console Engineer". */
export const stationWords = (typeName: string): string => typeName.replace(/^Station/, '').replace(/([a-z])([A-Z])/g, '$1 $2');

/** Puts a chosen-only "mixed" entry on select `s` while `mixed`, chosen; takes it off otherwise. */
function showMixed(s: HTMLSelectElement, mixed: boolean): void {
  const had = [...s.children].find((o) => (o as HTMLOptionElement).value === 'mixed');
  if (!mixed) {
    had?.remove();
    return;
  }
  if (!had) {
    const o = new Option(TEXT.surface.mixed, 'mixed');
    o.disabled = true;
    s.prepend(o);
  }
  s.value = 'mixed';
}

const to255 = (q: number): number => Math.round(q / 257);
const rgbOfHex = (h: string): [number, number, number] | null => {
  const m = /^#?([0-9a-f]{6})$/i.exec(h.trim());
  if (!m) return null;
  const n = parseInt(m[1]!, 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};

/** A fade of two values over the picked faces: linear along their longest side, or radial from their middle. */
function fadeOver<T>(d: api.Design, sel: readonly api.UvSelection[], kind: 'linear' | 'radial', values: readonly [T, T]): api.Fade<T> | null {
  const b = pickedBox(pickedMeshes(d, sel));
  if (!b) return null;
  const mid = [0, 1, 2].map((k) => (b.min[k]! + b.max[k]!) / 2) as unknown as api.Vec3;
  const size = [0, 1, 2].map((k) => b.max[k]! - b.min[k]!);
  if (kind === 'radial') {
    const radius = Math.hypot(size[0]!, size[1]!, size[2]!) / 2;
    return radius > 0 ? ({ center: mid, radius, values } as unknown as api.Fade<T>) : null;
  }
  const axis = size.indexOf(Math.max(...size));
  if (!(size[axis]! > 0)) return null;
  const from = [...mid] as unknown as api.Vec3, to = [...mid] as unknown as api.Vec3;
  (from as unknown as number[])[axis] = b.min[axis]!;
  (to as unknown as number[])[axis] = b.max[axis]!;
  return { from, to, values } as unknown as api.Fade<T>;
}

/** The glow (0 to 1 a channel) or effect intensity at each corner of faces `sel`, one after another: every corner, or those within core's reach of a point of `at`. */
const cornerValues = (d: api.Design, sel: readonly api.UvSelection[], what: FadeWhat, at?: readonly api.Vec3[]): Float32Array =>
  questions.cornerValues({ design: d, companion: api.EMPTY_COMPANION }, sel, what, at ?? null);

/** The one value all of `xs` (cornerValues) hold, as an edit takes it, or null when they differ or there are none. */
function oneValue(xs: Float32Array, what: FadeWhat): FadeValue | null {
  if (!xs.length) return null;
  if (what === 'intensity') {
    const v = Number(xs[0]!.toPrecision(7));
    return xs.every((x) => Math.abs(x - xs[0]!) < 1e-6) ? (Math.fround(v) === xs[0] ? v : xs[0]!) : null;
  }
  // Read as the panel shows a glow, 8 bits a channel: corners that show the same color count as one.
  const c = [...xs.subarray(0, 3)].map((x) => Math.round(x * 255)) as [number, number, number];
  return xs.every((x, i) => Math.round(x * 255) === c[i % 3]) ? c : null;
}

function select(field: string, opts: readonly [string, string][], title = ''): HTMLSelectElement {
  const s = el('select');
  s.dataset.field = field;
  if (title) s.title = title;
  for (const [v, l] of opts) s.append(new Option(l, v));
  return s;
}

/** A slider 0 to `max` in steps of `step`. */
function slider(field: string, max = 1, step = 0.01, title = ''): HTMLInputElement {
  const s = el('input');
  s.type = 'range';
  s.min = '0';
  s.max = String(max);
  s.step = String(step);
  s.dataset.field = field;
  if (title) s.title = title;
  return s;
}

const pct = (v: number): string => `${Math.round(v * 100)}%`;
/** A color input's value for no paint (white, so a pick starts from it) and no glow (black). */
const WHITE = hexOf([255, 255, 255]).toLowerCase(), BLACK = hexOf([0, 0, 0]).toLowerCase();

/** Panels made so far: each one's ids start with its own number. */
let panelCount = 0;

export class FinishPanel {
  readonly element: HTMLElement;
  private readonly deps: FinishDeps;
  private faces: api.UvSelection[] = [];
  private values: FinishValues | null = null;
  private read: FaceRead | null = null;
  private readonly body: HTMLElement;
  private readonly head: HTMLElement;
  private readonly rowsOf: FinishRows;
  private readonly fields: Map<string, HTMLInputElement | HTMLSelectElement>;
  private readonly rows: Map<string, HTMLElement>;
  private readonly uid = `fin${++panelCount}`;
  private readonly stationNote: HTMLElement;
  private readonly fromFaceRow: HTMLElement;
  private readonly designRow: HTMLElement;
  private readonly keepColor: HTMLButtonElement;
  private readonly fromFaceText: HTMLElement;
  private readonly applyButton: HTMLButtonElement;
  private readonly previews: HTMLButtonElement[] = [];
  /** The buttons of Detail and Own texels. */
  private readonly marks: HTMLButtonElement[] = [];
  /** The mapping last laid by this panel, on which faces with which texture: the Mapping row says it while they are shown. */
  private laid: { host: DocumentHost; key: string; mapping: string } | null = null;
  /** Lamp's step, which the paint picker's color joins (amend) so the lamp and its color are one undo step. */
  private lamp: { host: DocumentHost; version: number; faces: api.UvSelection[] } | null = null;
  /** The fades sent from here, for the values they started from. */
  private readonly fades = new FadeMemory();
  /** The design and state this panel last showed, to tell when a save settled it in place. */
  private shownMark: { readonly host: DocumentHost; readonly mark: string } | null = null;
  /** The place each Fade row last showed a remembered fade at, so the row goes back to None when that fade is gone. */
  private readonly fadeShown: Record<FadeWhat, string | null> = { glow: null, intensity: null };
  /** Glow and intensity changes run one after another: a quick second one waits for the first's step. */
  private corners: Promise<unknown> = Promise.resolve();
  private disposed = false;
  /** Where each slider stood when the panel last set it: a drag back to there needs no preview. */
  private readonly stood = new Map<string, string>();
  /** The parts drawn as the slider under the pointer would leave them. */
  private readonly previewed = new Set<number>();
  private next: api.Edit | null = null;
  private cancelFrame: (() => void) | null = null;
  /** Counts the slider's moves, so a step that lands during a later drag leaves that drag's preview up. */
  private moves = 0;
  /** What the Size field last showed by itself (not typed): a unit change shows it again in the new unit while the field still holds it. */
  private sizeText: string | null = null;
  private offUnits: (() => void) | null = null;

  constructor(private readonly ctx: WorkspaceContext, parent: HTMLElement, deps?: Partial<FinishDeps>) {
    this.deps = {
      host: () => ctx.session.host,
      status: ctx.status,
      units: () => ctx.units(),
      readSources: (files) => window.drydock.textureSources(files),
      setPreview: () => undefined,
      ...deps,
    };
    const t = TEXT.surface.finish;
    this.element = el('div', 'finish');
    this.element.id = 'finish';
    this.head = el('p', 'fin-head');
    this.body = el('div', 'fin-rows');
    this.element.append(this.head, this.body);
    this.rowsOf = new FinishRows(this.uid, this.body);
    this.fields = this.rowsOf.fields;
    this.rows = this.rowsOf.rows;

    // Texture: the list's textures; Mapping (and Size for a Surface) under it.
    const texture = select('texture', [], t.textureTip);
    texture.addEventListener('change', () => void this.applyTexture());
    const mapping = select('mapping', [], t.mappingTip);
    mapping.addEventListener('change', () => void this.applyTexture());
    const size = el('input');
    size.type = 'text';
    size.className = 'size';
    size.dataset.field = 'size';
    size.title = t.sizeTip;
    size.addEventListener('change', () => void this.applyTexture());
    this.rowsOf.add('texture', 'texture', t.texture, [texture], { texture });
    this.rowsOf.add('texture', 'mapping', t.mapping, [mapping], { mapping }, true);
    this.rowsOf.add('texture', 'size', t.size, [size], { size }, true);
    // Detail and Own texels, for the next unwrap or pack: with faces picked (a whole part takes neither).
    const marks = (ids: readonly (readonly [SurfaceFaceId, string])[], tip: string): HTMLElement => {
      const g = el('div', 'seg');
      g.setAttribute('role', 'group');
      for (const [id, word] of ids) {
        const b = el('button', '', word);
        b.type = 'button';
        b.title = tip;
        b.dataset.mark = id;
        b.addEventListener('click', () => void runSurfaceFace(this.deps.host(), id, this.faces, this.deps.status));
        g.append(b);
        this.marks.push(b);
      }
      return g;
    };
    const f = TEXT.surface.uv.face;
    const detail = marks([['detail:high', f.row.high], ['detail:normal', f.row.normal], ['detail:low', f.row.low]], f.detailTip);
    const texels = marks([['share', f.row.share], ['own', f.row.own]], f.ownTip);
    this.rowsOf.add('texture', 'detail', f.row.detail, [detail], {}, false, detail);
    this.rowsOf.add('texture', 'texels', f.row.texels, [texels], {}, false, texels);

    // Paint: the color, Blend, Bare; own color or a theme color.
    const paint = el('input');
    paint.type = 'color';
    paint.dataset.field = 'paint';
    paint.title = t.paintTip;
    // A picker Lamp opened and closed with no color, or opened again by the user for a color of its own, leaves no Lamp
    // armed: a later color is its own step, not folded into Lamp's (final review triage T6-1). Lamp's own click on the
    // picker (lampClick) keeps it.
    let lampClick = false;
    paint.addEventListener('cancel', () => {
      this.lamp = null;
    });
    paint.addEventListener('click', () => {
      if (!lampClick) this.lamp = null;
    });
    paint.addEventListener('change', () => {
      const rgb = rgbOfHex(paint.value);
      if (!rgb) return;
      const lamp = this.lamp;
      this.lamp = null;
      if (lamp) return void this.lampColor(lamp, rgb);
      const blend = this.values?.blend;
      const a = typeof blend === 'number' && blend > 0 ? Math.round(blend * 65535) : 65535;
      void this.finish({ paint: { spec: 1, a, r: rgb[0] * 257, g: rgb[1] * 257, b: rgb[2] * 257, pad: 0 }, colorTheme: null });
    });
    const blend = slider('blend', 1, 0.01, t.blendTip);
    this.slide(blend, 'blend', pct, (v) => {
      const rgb = rgbOfHex(paint.value) ?? [255, 255, 255];
      return v <= 0 ? { paint: null } : { paint: { spec: 1, a: Math.round(v * 65535), r: rgb[0] * 257, g: rgb[1] * 257, b: rgb[2] * 257, pad: 0 } };
    });
    const bare = el('input');
    bare.type = 'checkbox';
    bare.dataset.field = 'bare';
    bare.title = t.bareTip;
    bare.addEventListener('change', () => {
      if (bare.checked) void this.finish({ paint: null, colorTheme: null });
      else paint.click();
    });
    const theme = select('theme', [['-1', t.ownColor], ...t.themes.map((name, i): [string, string] => [String(i), name])], t.themeTip);
    theme.addEventListener('change', () => {
      if (theme.value === 'mixed') return;
      const n = Number(theme.value);
      // A theme color shows only through some paint: none yet gives full paint.
      const p = this.values?.paint;
      const keep = typeof this.values?.blend === 'number' && this.values.blend > 0;
      void this.finish(n < 0 ? { colorTheme: null } : keep || p === 'mixed' ? { colorTheme: n } : { colorTheme: n, paint: { spec: 1, a: 65535, r: 0, g: 0, b: 0, pad: 0 } });
    });
    this.rowsOf.add('paint', 'paint', t.color, [this.rowsOf.colorButton('paint', paint)], { paint });
    this.rowsOf.add('paint', 'blend', t.blend, [blend, this.rowsOf.valueEl('blend')], { blend }, true);
    this.rowsOf.add('paint', 'bare', t.bare, [bare], { bare }, true);
    this.rowsOf.add('paint', 'theme', t.theme, [theme], { theme }, true);
    // The design's own colors, as swatches that paint with one.
    this.designRow = el('span', 'fin-swatches');
    this.rowsOf.add('paint', 'design', TEXT.surface.sheets.colors.heading, [this.designRow], {}, true, this.designRow);

    // Surface: opacity, shine, reflectivity, self-lit.
    const opacity = slider('opacity');
    this.slide(opacity, 'opacity', pct, (v) => ({ opacity: v }));
    const shine = slider('shine');
    this.slide(shine, 'shine', pct, (v) => ({ shine: v }));
    const reflectivity = slider('reflectivity');
    this.slide(reflectivity, 'reflectivity', pct, (v) => ({ reflectivity: v }));
    const selfLit = slider('selfIllumination', 1, 0.01, t.selfLitTip);
    this.slide(selfLit, 'selfIllumination', pct, (v) => ({ selfIllumination: v }));
    this.rowsOf.add('surface', 'opacity', t.opacity, [opacity, this.rowsOf.valueEl('opacity')], { opacity });
    this.rowsOf.add('surface', 'shine', t.shine, [shine, this.rowsOf.valueEl('shine')], { shine });
    this.rowsOf.add('surface', 'reflectivity', t.reflectivity, [reflectivity, this.rowsOf.valueEl('reflectivity')], { reflectivity });
    this.rowsOf.add('surface', 'selfLit', t.selfLit, [selfLit, this.rowsOf.valueEl('selfIllumination')], { selfIllumination: selfLit });

    // Glow: the color at the picked faces' corners or the picked corners, with a fade.
    const glow = el('input');
    glow.type = 'color';
    glow.dataset.field = 'glow';
    glow.title = t.glowTip;
    const glowAt = select('glowAt', [['faces', t.atFaces], ['corners', t.atCorners]], t.atCornersTip);
    glowAt.value = 'faces';
    const glowFade = select('glowFade', [['none', t.fades.none], ['linear', t.fades.linear], ['radial', t.fades.radial]], t.fadeTip);
    glowFade.value = 'none';
    const glowEnd = el('input');
    glowEnd.type = 'color';
    glowEnd.value = BLACK;
    glowEnd.dataset.field = 'glowEnd';
    glowEnd.title = t.fadeEnd;
    const sendGlow = (): void => {
      const a = rgbOfHex(glow.value), b = rgbOfHex(glowEnd.value);
      if (!a) return;
      void this.corner('glow', glowFade.value as 'none' | FadeKind, a, b ?? a);
    };
    glow.addEventListener('change', sendGlow);
    glowEnd.addEventListener('change', () => {
      if (glowFade.value !== 'none') this.fade('glow');
    });
    // Choosing a fade applies it at once, from the value the faces have or the one their fade started from.
    glowFade.addEventListener('change', () => {
      this.syncRows();
      this.fade('glow');
    });
    glowAt.addEventListener('change', () => this.showFade('glow'));
    this.rowsOf.add('glow', 'glow', t.color, [this.rowsOf.colorButton('glow', glow)], { glow });
    this.rowsOf.add('glow', 'glowAt', t.at, [glowAt], { glowAt }, true);
    this.rowsOf.add('glow', 'glowFade', t.fade, [glowFade], { glowFade }, true);
    this.rowsOf.add('glow', 'glowEnd', t.fadeEnd, [this.rowsOf.colorButton('glowEnd', glowEnd)], { glowEnd }, true);

    // System: none or one of the nine; the station (or the number) for the numbered ones; layout, intensity, dimming.
    const system = select('system', [['none', TEXT.surface.systems.none], ...SYSTEM_ORDER.map((s): [string, string] => [s, TEXT.surface.systems[s]])], t.systemTip);
    system.value = 'none';
    system.addEventListener('change', () => {
      this.syncRows();
      if (system.value !== 'mixed') void this.tie(system.value === 'none' ? null : (system.value as api.SystemName));
    });
    const station = select('station', []);
    station.addEventListener('change', () => {
      const s = this.fields.get('system')!.value;
      if (s !== 'none') void this.tie(s as api.SystemName);
    });
    this.stationNote = el('p', 'note');
    this.stationNote.dataset.note = 'station';
    const layout = select('layout', [['frame', t.layouts.frame], ['flat', t.layouts.flat]], t.layoutTip);
    layout.value = 'frame';
    layout.addEventListener('change', () => {
      if ((this.values?.effect ?? 0) === 0) return;
      void this.commit(TEXT.surface.finish.steps.finish, [api.setEffectUV(this.faces, layout.value as 'frame' | 'flat')]);
    });
    const intensity = slider('intensity', 2, 0.05, t.intensityTip);
    intensity.addEventListener('input', () => {
      this.rowsOf.show('intensity', Number(intensity.value).toFixed(2));
      this.preview(this.moved(intensity, 'intensity') ? this.intensityEdit(Number(intensity.value)) : null);
    });
    const intensityFade = select('intensityFade', [['none', t.fades.none], ['linear', t.fades.linear], ['radial', t.fades.radial]], t.fadeTip);
    intensityFade.value = 'none';
    const intensityEnd = el('input');
    intensityEnd.type = 'number';
    intensityEnd.step = '0.05';
    intensityEnd.value = '0';
    intensityEnd.dataset.field = 'intensityEnd';
    intensityEnd.title = t.fadeEnd;
    const sendIntensity = (): void => {
      const a = Number(intensity.value), b = Number(intensityEnd.value);
      if (!Number.isFinite(a)) return;
      this.settle(this.corner('intensity', intensityFade.value as 'none' | FadeKind, a, Number.isFinite(b) ? b : a));
    };
    intensity.addEventListener('change', sendIntensity);
    intensityEnd.addEventListener('change', () => {
      if (intensityFade.value !== 'none') this.fade('intensity');
    });
    intensityFade.addEventListener('change', () => {
      this.syncRows();
      this.fade('intensity');
    });
    const dim = el('input');
    dim.type = 'checkbox';
    dim.checked = true;
    dim.dataset.field = 'dimOwnGlow';
    dim.title = t.dimOwnGlowTip;
    const preview = el('span', 'seg');
    preview.dataset.group = 'preview';
    preview.setAttribute('role', 'group');
    for (const s of ['off', 'low', 'high'] as const) {
      const b = el('button', '', TEXT.surface.header.states[s]);
      b.type = 'button';
      b.dataset.preview = s;
      b.title = TEXT.surface.header.stateTip;
      b.addEventListener('click', () => {
        this.deps.setPreview(s);
        this.refreshPreview();
      });
      this.previews.push(b);
      preview.append(b);
    }
    this.rowsOf.add('system', 'system', t.system, [system], { system });
    this.rowsOf.add('system', 'station', t.stationLabel, [station, this.stationNote], { station }, true);
    this.rowsOf.add('system', 'layout', t.layout, [layout], { layout }, true);
    this.rowsOf.add('system', 'intensity', t.intensity, [intensity, this.rowsOf.valueEl('intensity')], { intensity }, true);
    this.rowsOf.add('system', 'intensityFade', t.fade, [intensityFade], { intensityFade }, true);
    this.rowsOf.add('system', 'intensityEnd', t.fadeEnd, [intensityEnd], { intensityEnd }, true);
    this.rowsOf.add('system', 'dimOwnGlow', t.dimOwnGlow, [dim], { dimOwnGlow: dim }, true);
    this.rowsOf.add('system', 'preview', t.preview, [preview], {}, true, preview);

    // Look: the named looks; Lamp opens the paint color picker after it.
    const look = select('look', [['', t.chooseLook], ...(Object.keys(api.LOOKS) as api.LookName[]).map((l): [string, string] => [l, TEXT.surface.looks[l] ?? l])], t.lookTip);
    look.addEventListener('change', () => {
      const name = look.value as api.LookName;
      look.value = '';
      if (!name) return;
      const faces = this.faces;
      const host = this.deps.host();
      void this.commit(TEXT.surface.finish.steps.look(TEXT.surface.looks[name] ?? name), [api.applyLook(faces, name)]).then((ok) => {
        // The lamp's color, when picked, joins this step (lampColor).
        const version = host.lastVersion;
        if (ok && name === 'lamp' && version !== null && version !== undefined) this.lamp = { host, version, faces };
      });
      if (name === 'lamp') {
        lampClick = true;
        try {
          paint.click();
        } finally {
          lampClick = false;
        }
      }
    });
    this.rowsOf.add('look', 'look', t.look, [look], { look });

    // From face: the eyedropper's reading, and Apply to picked.
    this.fromFaceText = el('span', 'from-face');
    const apply = el('button', '', t.applyPicked);
    apply.type = 'button';
    apply.dataset.action = 'applyRead';
    apply.addEventListener('click', () => void this.applyRead());
    const pair = el('span', 'pair');
    pair.dataset.group = 'fromFace';
    pair.setAttribute('role', 'group');
    const keep = el('button', '', TEXT.surface.sheets.colors.addRead);
    keep.type = 'button';
    keep.title = TEXT.surface.sheets.colors.addReadTip;
    keep.dataset.action = 'addColor';
    keep.addEventListener('click', () => void this.addReadColor());
    this.keepColor = keep;
    pair.append(this.fromFaceText, apply, keep);
    this.fromFaceRow = this.rowsOf.add(null, 'fromFace', t.fromFace, [pair], {}, false, pair);
    this.fromFaceRow.title = t.fromFaceTip;
    this.fromFaceRow.hidden = true;
    // Outside the rows, which hide while nothing is picked: the reading shows then too, its Apply grayed.
    this.element.append(this.fromFaceRow);
    this.applyButton = apply;
    this.syncRows();
    parent.append(this.element);
    this.show([]);
    this.refreshPreview();
    this.offUnits = this.deps.onUnits?.(() => this.showSizeAgain()) ?? null;
  }

  /** The Size field in the window's unit now, unless a size was typed in it: its text then stays the user's. */
  private showSizeAgain(): void {
    if (this.disposed) return;
    const field = this.fields.get('size') as HTMLInputElement | undefined;
    if (!field || field.value !== this.sizeText) return;
    field.value = this.sizeText = this.sizeShown(this.deps.host()).text;
  }

  /** Shows faces `faces` (pickedFaces'): their values, "mixed" where they differ; none shows a line saying how to pick. */
  show(faces: api.UvSelection[]): void {
    if (this.disposed) return;
    if (this.lamp && JSON.stringify(this.lamp.faces) !== JSON.stringify(faces)) this.lamp = null;
    if (this.previewed.size && JSON.stringify(this.faces) !== JSON.stringify(faces)) this.unpreview();
    this.faces = faces;
    this.syncApply();
    const h = this.deps.host();
    // A save settles the state shown in place (no step, a new mark): the fades it held it still holds.
    if (this.shownMark && this.shownMark.host === h && h.inPlace && h.mark !== this.shownMark.mark) this.fades.followed(h, this.shownMark.mark, h.mark);
    this.shownMark = { host: h, mark: h.mark };
    const v = (this.values = faces.length ? questions.finishValues({ design: h.design, companion: h.companion }, faces) : null);
    this.head.textContent = v && v.count ? TEXT.surface.finish.picked(v.count) : TEXT.surface.finish.none;
    this.body.hidden = !v || v.count === 0;
    if (!v) return;
    const mixed = TEXT.surface.mixed;
    // Texture, its mapping and size.
    let list: api.SurfaceEntry['textures'] = [];
    try {
      list = api.surfaceOf(h.design, h.companion).textures;
    } catch (err) {
      noAnswer('the texture list', err);
      list = [];
    }
    const texture = this.fields.get('texture') as HTMLSelectElement;
    texture.replaceChildren(new Option(v.texture === 'mixed' ? mixed : TEXT.surface.finish.noTexture, ''), ...list.map((x) => new Option(x.name, x.id)));
    texture.value = typeof v.texture === 'string' && v.texture !== 'mixed' ? v.texture : '';
    const chosen = list.find((x) => x.id === texture.value);
    const surface = chosen ? chosen.repeats : true;
    const m = TEXT.surface.finish.mappings;
    const mapping = this.fields.get('mapping') as HTMLSelectElement;
    const kinds: (keyof typeof m)[] = surface ? ['auto', 'keep', 'facing', 'box', 'cylinder', 'plane'] : ['auto', 'keep', 'fit'];
    mapping.replaceChildren(...kinds.map((k) => new Option(m[k], k)));
    const laid = this.laid;
    mapping.value = laid && laid.host === h && laid.key === this.laidKey(texture.value) && kinds.includes(laid.mapping as keyof typeof m) ? laid.mapping : 'auto';
    const sizeRow = this.element.querySelector('[data-row="size"]') as HTMLElement | null;
    if (sizeRow) sizeRow.hidden = !surface;
    (this.fields.get('size') as HTMLInputElement).value = this.sizeText = this.sizeShown(h).text;
    this.showMarks(h, faces);
    // Paint.
    const paint = this.fields.get('paint') as HTMLInputElement;
    paint.value = typeof v.paint === 'string' && v.paint !== 'mixed' && v.paint !== '' ? v.paint.toLowerCase() : WHITE;
    this.rowsOf.colorShown('paint', v.paint === 'mixed' ? 'mixed' : paint.value && typeof v.paint === 'string' && v.paint !== '' ? paint.value : null);
    this.setSlider('blend', v.blend, pct);
    const own = swatches(h.companion, null, (_name, [r, g, b]) => {
      void this.finish({ paint: { spec: 1, a: 65535, r: r * 257, g: g * 257, b: b * 257, pad: 0 }, colorTheme: null });
    });
    this.designRow.replaceChildren(...(own ? [own] : []));
    this.rows.get('design')!.hidden = !own;
    (this.fields.get('bare') as HTMLInputElement).checked = v.blend === 0 && !v.plain; // plain faces show no texture, and ticking it brings theirs back
    const theme = this.fields.get('theme') as HTMLSelectElement;
    showMixed(theme, v.theme === 'mixed');
    if (v.theme !== 'mixed') theme.value = typeof v.theme === 'number' ? String(v.theme) : '-1';
    for (const k of ['opacity', 'shine', 'reflectivity', 'selfIllumination'] as const) this.setSlider(k, v[k], pct);
    // Glow.
    const glow = this.fields.get('glow') as HTMLInputElement;
    glow.value = typeof v.glow === 'string' && v.glow !== 'mixed' ? v.glow.toLowerCase() : BLACK;
    this.rowsOf.colorShown('glow', v.glow === 'mixed' ? 'mixed' : typeof v.glow === 'string' && glow.value !== BLACK ? glow.value : null);
    this.showFade('glow');
    // System.
    const sys = typeof v.effect === 'number' ? systemOf(v.effect) : null;
    const system = this.fields.get('system') as HTMLSelectElement;
    showMixed(system, v.effect === 'mixed');
    if (v.effect !== 'mixed') system.value = sys ?? 'none';
    this.fillStations(sys, typeof v.effect === 'number' ? v.effect : 0);
    this.setSlider('intensity', v.intensity, (x) => x.toFixed(2));
    this.showFade('intensity');
    this.syncRows();
  }

  /** Detail and Own texels as the picked faces have them; with whole parts picked the two rows go. */
  private showMarks(h: DocumentHost, faces: readonly api.UvSelection[]): void {
    const named = faces.every((x) => Array.isArray(x.faces));
    for (const n of ['detail', 'texels']) this.rows.get(n)!.hidden = !named;
    if (!named) return;
    let now: FaceUvMarks | null = null;
    try {
      now = faceUvMarks(h.design, h.companion, faces);
    } catch (err) {
      noAnswer("the picked faces' detail", err);
    }
    for (const b of this.marks) {
      const id = b.dataset.mark!;
      const on = now !== null && (id === 'own' ? now.own === true : id === 'share' ? now.own === false : id === `detail:${now.detail}`);
      b.classList.toggle('on', on);
      b.setAttribute('aria-pressed', String(on));
    }
  }

  /**
   * Another design opened in the window: what the panel holds of the one before goes. Its texture ids and part ids mean
   * other things here, so the eyedropper's reading, the fades and the mapping last laid can't be used on it.
   */
  designChanged(): void {
    this.unpreview();
    this.fromFace(null);
    this.fades.clear();
    this.laid = null;
    this.lamp = null;
    this.fadeShown.glow = this.fadeShown.intensity = null;
    for (const [f, v] of [['glowAt', 'faces'], ['glowFade', 'none'], ['glowEnd', BLACK], ['intensityFade', 'none'], ['intensityEnd', '0']] as const) this.fields.get(f)!.value = v;
    this.syncRows();
  }

  /** Shows the view's effect state on the preview buttons: Off, Low or High on; none for Live. */
  refreshPreview(): void {
    const s = this.deps.effectState?.() ?? 'live';
    for (const b of this.previews) {
      b.classList.toggle('on', b.dataset.preview === s);
      b.setAttribute('aria-pressed', String(b.dataset.preview === s));
    }
  }

  /** The eyedropper's reading: shown in the From face row until another; null hides it. */
  fromFace(read: FaceRead | null): void {
    this.read = read;
    this.fromFaceRow.hidden = read === null;
    this.syncApply();
    if (!read) return;
    const f = read.finish;
    this.keepColor.hidden = !f.paint;
    const parts = [read.textureName];
    if (read.strip) parts.push(TEXT.surface.sheets.strips.placed(read.strip.name, read.strip.placed.lay, read.strip.placed.flip, read.strip.placed.turn));
    if (f.paint) parts.push(hexOf([to255(f.paint.r), to255(f.paint.g), to255(f.paint.b)]));
    if (f.opacity !== undefined && f.opacity !== 1) parts.push(pct(f.opacity));
    this.fromFaceText.textContent = parts.filter(Boolean).join(', ');
  }

  /** Apply to picked works with faces picked; with none it is grayed and says why. */
  private syncApply(): void {
    const none = this.faces.length === 0;
    this.applyButton.disabled = none;
    this.applyButton.title = none ? TEXT.surface.finish.applyNeedsFaces : '';
  }

  dispose(): void {
    this.unpreview();
    this.disposed = true;
    this.offUnits?.();
    this.offUnits = null;
    this.element.remove();
  }

  // ---------------------------------------------------------------- rows

  /** Hides the rows the system and the fades leave unused. */
  private syncRows(): void {
    const hide = (n: string, h: boolean): void => {
      const r = this.rows.get(n);
      if (r) r.hidden = h;
    };
    const value = (f: string): string => this.fields.get(f)?.value ?? '';
    const sys = value('system');
    const tied = sys !== 'none' && sys !== '';
    hide('station', !(sys in NUMBERED));
    for (const n of ['layout', 'intensity', 'intensityFade', 'dimOwnGlow', 'preview']) hide(n, !tied);
    hide('intensityEnd', !tied || (value('intensityFade') || 'none') === 'none');
    hide('glowEnd', (value('glowFade') || 'none') === 'none');
  }

  private setSlider(name: string, v: Mixed<number>, words: (x: number) => string): void {
    const s = this.fields.get(name) as HTMLInputElement;
    if (typeof v === 'number') s.value = String(v);
    this.stood.set(name, s.value);
    this.rowsOf.show(name, v === 'mixed' ? TEXT.surface.mixed : typeof v === 'number' ? words(v) : '');
  }

  /** A slider that shows its value, in words and on the faces, as it moves, and sends one setFinish at its release. */
  private slide(s: HTMLInputElement, name: string, words: (x: number) => string, patch: (v: number) => api.FinishPatch): void {
    s.addEventListener('input', () => {
      this.rowsOf.show(name, words(Number(s.value)));
      this.preview(this.moved(s, name) && this.faces.length ? api.setFinish(this.faces, patch(Number(s.value))) : null);
    });
    s.addEventListener('change', () => {
      const v = Number(s.value);
      if (Number.isFinite(v)) this.settle(this.finish(patch(v)));
    });
  }

  private moved(s: HTMLInputElement, name: string): boolean {
    return s.value !== this.stood.get(name);
  }

  /** The intensity edit the slider's release would send (sendCorner's), or null when there is none. */
  private intensityEdit(a: number): api.Edit | null {
    if (!this.faces.length || !Number.isFinite(a)) return null;
    const kind = this.fields.get('intensityFade')!.value as 'none' | FadeKind;
    const b = Number(this.fields.get('intensityEnd')!.value);
    const h = this.deps.host();
    const value = kind === 'none' ? a : fadeOver(h.design, linkedFaces(h.companion, this.faces), kind, [a, Number.isFinite(b) ? b : a] as const);
    return value === null ? null : api.setEffectIntensity(this.faces, value as number | api.Fade<number>);
  }

  /** Shows the faces as `edit` would leave them, at the next frame and without a step; null shows them as they are. */
  private preview(edit: api.Edit | null): void {
    this.moves++;
    if (!edit) return this.unpreview();
    this.next = edit;
    if (this.cancelFrame) return;
    let ran = false;
    const run = (): void => {
      ran = true;
      this.cancelFrame = null;
      this.drawPreview();
    };
    if (typeof requestAnimationFrame !== 'function') return run();
    const id = requestAnimationFrame(run);
    if (!ran) this.cancelFrame = () => cancelAnimationFrame(id);
  }

  private drawPreview(): void {
    const h = this.deps.host();
    const r = this.next ? previewEdit(h.design, h.companion, linkedEdits(h.companion, [this.next])) : null;
    // A refusal is said at the release, by the step.
    if (!r || !('design' in r)) return;
    for (const part of linkedParts(h.companion, this.faces.map((x) => x.part))) {
      this.scenePreview(part, r.design);
      this.previewed.add(part);
    }
    letGo(r.design, h.design);
  }

  /** The step the slider made is in (or refused): the view draws the design again, unless the slider moved since. */
  private settle(step: Promise<unknown>): void {
    const at = this.moves;
    void step.finally(() => {
      if (at === this.moves) this.unpreview();
    });
  }

  private unpreview(): void {
    this.cancelFrame?.();
    this.cancelFrame = null;
    this.next = null;
    for (const part of this.previewed) this.scenePreview(part, null);
    this.previewed.clear();
  }

  private scenePreview(part: number, d: api.Design | null): void {
    if (this.deps.scenePreview) return this.deps.scenePreview(part, d);
    const view = this.ctx.view;
    view?.scene.setStatePreview?.(part, d ? questions.drawPart({ design: d, companion: this.deps.host().companion }, part) : null, 'finish');
    view?.viewport.invalidate();
  }

  /** The station row for system `sys`: the ship's stations (or the numbers when it has none), the one effect `e` shows chosen. */
  private fillStations(sys: api.SystemName | null, e: number): void {
    const station = this.fields.get('station') as HTMLSelectElement;
    const t = TEXT.surface.finish;
    this.stationNote.textContent = '';
    this.stationNote.hidden = true;
    if (!sys || !(sys in NUMBERED)) {
      station.replaceChildren();
      return;
    }
    const n = NUMBERED[sys as keyof typeof NUMBERED];
    const h = this.deps.host();
    const ss = stationsFor(h.design, sys as keyof typeof NUMBERED);
    if (ss.length) {
      station.replaceChildren(...ss.map(([id, name]) => new Option(labelOf(h, id) ?? t.station(stationWords(name), id), `s:${id}`)));
      // The station the faces follow: the first (lowest id) whose effect number is theirs, as core's effectFor gives it.
      const by = ss.find((x) => x[2] === e);
      if (by) station.value = `s:${by[0]}`;
      else if (e >= n.first && e < n.first + n.count) {
        // Tied by a number no station gives: that number, listed after them.
        station.append(new Option(t.index(e - n.first + 1), `i:${e - n.first + 1}`));
        station.value = `i:${e - n.first + 1}`;
      } else station.value = `s:${ss[0]![0]}`;
    } else {
      station.replaceChildren(...Array.from({ length: n.count }, (_, i) => new Option(t.index(i + 1), `i:${i + 1}`)));
      this.stationNote.textContent = t.noStations(t.stationNames[sys as keyof typeof NUMBERED]);
      this.stationNote.hidden = false;
      if (e >= n.first && e < n.first + n.count) station.value = `i:${e - n.first + 1}`;
    }
  }

  // ---------------------------------------------------------------- edits

  /**
   * Sends `edits` as one step named `label`; a refusal shows core's sentence. Nothing without faces. `on` is the design
   * and the faces an edit was asked on before a wait: a design closed meanwhile refuses it, saying so. Linked copies take it too.
   */
  private async commit(label: string, edits: api.Edit[], on: { host: DocumentHost; faces: readonly api.UvSelection[] } = { host: this.deps.host(), faces: this.faces }, say: (notes: readonly string[]) => string | null = proportionsLine): Promise<boolean> {
    // Any other change ends Lamp's wait for its color: a color picked after it is a step of its own.
    this.lamp = null;
    if (!on.faces.length) {
      this.deps.status(TEXT.surface.pickFirst, 'problem');
      return false;
    }
    return (await commitEditsOrReport(on.host, label, linkedEdits(on.host.companion, edits), this.deps.status, say)) === null;
  }

  private finish(patch: api.FinishPatch): Promise<boolean> {
    return this.commit(TEXT.surface.finish.steps.finish, [api.setFinish(this.faces, patch)]);
  }

  /** The corners glow or intensity goes on now: undefined for every corner of the faces, else the picked corners. */
  private cornersAt(what: FadeWhat): api.Vec3[] | undefined {
    return what === 'glow' && this.fields.get('glowAt')!.value === 'corners' ? (this.deps.pickedCorners?.() ?? []) : undefined;
  }

  private place(what: FadeWhat, at: readonly api.Vec3[] | undefined): FadePlace {
    return { host: this.deps.host(), what, key: JSON.stringify([this.faces, at ?? null]) };
  }

  /** The Fade rows follow the fade on the faces; once it is gone from them (undone, say) Fade reads None again. */
  private showFade(what: FadeWhat): void {
    if (!this.faces.length) return;
    const at = this.cornersAt(what);
    const place = this.place(what, at);
    const f = this.fades.on(place, cornerValues(place.host.design, this.faces, what, at));
    const kind = this.fields.get(`${what}Fade`)!, end = this.fields.get(`${what}End`)!, start = this.fields.get(what)!;
    const text = (v: FadeValue): string => (typeof v === 'number' ? String(v) : hexOf(v).toLowerCase());
    if (f) {
      kind.value = f.kind;
      end.value = text(f.end);
      // The picker opens on the start, and the slider stands there; the text beside them still says mixed.
      if (this.values?.[what] === 'mixed') start.value = text(f.start);
    } else if (this.fadeShown[what] === place.key) kind.value = 'none';
    this.fadeShown[what] = f ? place.key : null;
    if (what === 'glow') this.rowsOf.colorShown('glowEnd', end.value || BLACK);
    this.syncRows();
  }

  /**
   * Fade or Fade to changed: the fade chosen, or None's one value, from the value the faces' fade started from, or the
   * one value they have. Faces that differ with no fade from here have no start: nothing is sent, and the status line says why.
   */
  private fade(what: FadeWhat): void {
    const t = TEXT.surface.finish;
    const at = this.cornersAt(what);
    const place = this.place(what, at);
    const now = cornerValues(place.host.design, this.faces, what, at);
    if (at && !at.length) return this.deps.status(t.atCornersTip, 'problem');
    const start = this.fades.on(place, now)?.start ?? oneValue(now, what);
    const kind = this.fields.get(`${what}Fade`)!.value as 'none' | FadeKind;
    if (start === null) {
      const why = kind === 'none' ? { glow: t.noneMixedGlow, intensity: t.noneMixedIntensity } : { glow: t.fadeMixedGlow, intensity: t.fadeMixedIntensity };
      return this.deps.status(why[what], 'note');
    }
    const typed = this.fields.get(`${what}End`)!.value;
    const end = what === 'glow' ? rgbOfHex(typed) : Number(typed);
    void this.corner(what, kind, start, end === null || (typeof end === 'number' && !Number.isFinite(end)) ? start : end);
  }

  /** Glow (an [r, g, b] each 0 to 255) or effect intensity at the picked faces' corners or the picked corners: `a`, or a fade from it to `b`. */
  private corner(what: FadeWhat, kind: 'none' | FadeKind, a: FadeValue, b: FadeValue): Promise<boolean> {
    const at = this.cornersAt(what);
    if (at && !at.length) {
      this.deps.status(TEXT.surface.finish.atCornersTip, 'problem');
      return Promise.resolve(false);
    }
    const place = this.place(what, at), faces = this.faces;
    const run = this.corners.then(() => this.sendCorner(place, faces, at, kind === 'none' ? a : { kind, start: a, end: b }));
    this.corners = run.catch(() => undefined);
    return run;
  }

  /** Sends one corner change as one step and remembers a fade; a change that would change nothing makes no step. */
  private async sendCorner(place: FadePlace, faces: api.UvSelection[], at: api.Vec3[] | undefined, v: FadeValue | SentFade): Promise<boolean> {
    const { host: h, what } = place;
    const f = typeof v === 'object' && 'kind' in v ? v : null;
    const value = f ? fadeOver(h.design, linkedFaces(h.companion, faces), f.kind, [f.start, f.end] as const) : v;
    if (value === null) return false;
    const steps = TEXT.surface.finish.steps;
    const edit = what === 'glow' ? api.setCornerGlow(faces, value as api.Rgb | api.Fade<api.Rgb>, at) : api.setEffectIntensity(faces, value as number | api.Fade<number>, at);
    // Run on the page first: whether it changes anything, and the values the fade leaves.
    const r = faces.length ? previewEdit(h.design, h.companion, linkedEdits(h.companion, [edit])) : null;
    const left = r && 'design' in r ? cornerValues(r.design, faces, what, at) : null;
    const none = r !== null && 'design' in r && r.design === h.design;
    if (r && 'design' in r) letGo(r.design, h.design);
    if (none) {
      // A radial fade over one face shows only its end: a new start changes no corner, and is still the one to go back to.
      if (f && JSON.stringify(oneValue(left!, what)) !== JSON.stringify(f.start)) this.fades.holding(place, f, left!);
      return true;
    }
    const answered = f && left ? this.fades.sending(place, f, left) : null;
    const ok = await this.commit(what === 'glow' ? steps.glow : steps.intensity, [edit], { host: h, faces });
    answered?.(ok);
    return ok;
  }

  /** Ties the faces to `system` (null unties), with the station or number chosen, the layout, the intensity and dimming. */
  private async tie(system: api.SystemName | null): Promise<boolean> {
    if (system === null) return this.commit(TEXT.surface.finish.steps.untie, [api.tieToSystem(this.faces, null)]);
    const station = this.fields.get('station') as HTMLSelectElement;
    const v = this.values;
    const was = typeof v?.effect === 'number' ? systemOf(v.effect) : null;
    // A system just picked: its station list first, the first entry chosen.
    if (was !== system) this.fillStations(system, 0);
    const opts: api.TieOptions = { layout: (this.fields.get('layout') as HTMLSelectElement).value as 'frame' | 'flat', dimOwnGlow: (this.fields.get('dimOwnGlow') as HTMLInputElement).checked };
    if (system in NUMBERED) {
      const [k, n] = (station.value || (station.children[0] as HTMLOptionElement | undefined)?.value || 'i:1').split(':');
      if (k === 's') opts.station = Number(n);
      else opts.index = Number(n);
    }
    if (typeof v?.intensity === 'number' && v.intensity !== 1) opts.intensity = v.intensity;
    return this.commit(TEXT.surface.finish.steps.tie(TEXT.surface.systems[system]), [api.tieToSystem(this.faces, system, opts)]);
  }

  /** The texture row's choice put on the faces as one step, with the mapping and (for a Surface) the size chosen. */
  private async applyTexture(): Promise<boolean> {
    const id = (this.fields.get('texture') as HTMLSelectElement).value;
    if (!id) {
      this.deps.status(TEXT.surface.finish.pickTexture, 'problem');
      return false;
    }
    // The design and faces it was asked on: both can change while the source images are read.
    const h = this.deps.host(), faces = this.faces, key = this.laidKey(id);
    const t = api.surfaceOf(h.design, h.companion).textures.find((x) => x.id === id);
    if (!t) return false;
    const mapping = (this.fields.get('mapping') as HTMLSelectElement).value;
    const opts: { projection?: 'keep' | 'repeat' | 'facing' | 'box' | 'cylinder' | 'plane' | 'fit'; size?: number } = {};
    if (mapping !== 'auto') opts.projection = mapping as NonNullable<typeof opts.projection>;
    if (t.repeats) {
      const text = (this.fields.get('size') as HTMLInputElement).value;
      const ft = parseLength(text, this.deps.units());
      const { text: was, stored } = this.sizeShown(h);
      // A size typed is laid. One only shown is sent with a named mapping, when the list has none of its own yet;
      // Automatic keeps the UVs, so it sends none.
      if (ft !== null && ft > 0 && (text !== was || (!stored && opts.projection !== undefined))) {
        opts.size = ft;
        // Laid again at that size, the image's shape kept: By facing, the game's, only when it is chosen.
        opts.projection ??= 'repeat';
      }
    }
    const sources = await sourcesById({ host: () => h, readSources: this.deps.readSources });
    const ok = await this.commit(TEXT.surface.finish.steps.texture(t.name), [api.applyTexture(faces, id, { ...opts, sources })], { host: h, faces });
    if (ok) this.laid = { host: h, key, mapping };
    return ok;
  }

  /** The Size field as it shows with nothing typed: the list's repeat size, else 2 of the window's unit; `stored` says which. */
  private sizeShown(h: Pick<DocumentHost, 'design' | 'companion'>): { text: string; stored: boolean } {
    const u = this.deps.units();
    let ft: number | null = null;
    try {
      ft = api.surfaceOf(h.design, h.companion).repeatSize;
    } catch (err) {
      noAnswer('the repeat size', err);
      ft = null; // a list that can't be read has no size
    }
    return { text: formatLength(ft ?? parseLength(`2 ${u}`, u) ?? 2, u), stored: ft !== null };
  }

  /** Which faces and texture a mapping was laid on: the key the Mapping row matches to say it again. */
  private laidKey(texture: string): string {
    return `${texture}|${JSON.stringify(this.faces)}`;
  }

  /**
   * Lamp's color: the lamp's own step made again with the color in it (the host's amend), so Lamp and its color are one
   * undo step; when another step came between (stale), the color is a step of its own.
   */
  private async lampColor(lamp: { host: DocumentHost; version: number; faces: api.UvSelection[] }, rgb: [number, number, number]): Promise<boolean> {
    const paint: api.FinishPatch = { paint: { spec: 1, a: 65535, r: rgb[0] * 257, g: rgb[1] * 257, b: rgb[2] * 257, pad: 0 }, colorTheme: null };
    const label = TEXT.surface.finish.steps.look(TEXT.surface.looks.lamp ?? 'lamp');
    if (lamp.host === this.deps.host()) {
      try {
        const r = await lamp.host.amend(lamp.version, label, linkedEdits(lamp.host.companion, [api.applyLook(lamp.faces, 'lamp'), api.setFinish(lamp.faces, paint)]));
        if (r !== 'stale') return true;
      } catch (err) {
        return (await commitEditsOrReport(lamp.host, label, () => {
          throw err;
        }, this.deps.status)) === null;
      }
    }
    return this.finish(paint);
  }

  /** The eyedropper's paint color as a design color, one step. */
  private async addReadColor(): Promise<void> {
    const paint = this.read?.finish.paint;
    if (!paint) return;
    const h = this.deps.host();
    const name = freeColorName(h.companion);
    await commitEditsOrReport(h, TEXT.surface.sheets.colors.setStep(name), [api.setDesignColors({ [name]: [to255(paint.r), to255(paint.g), to255(paint.b)] })], this.deps.status);
  }

  /** The eyedropper's reading on the picked faces: its texture (UVs kept, in proportion) and its finish, one step. */
  private async applyRead(): Promise<boolean> {
    const r = this.read;
    if (!r) return false;
    // The design and faces it was asked on: both can change while the source images are read.
    const h = this.deps.host(), faces = this.faces;
    const edits: api.Edit[] = [];
    // Laid like the face that was read: on its strip, the same way and as large.
    const on = r.strip?.placed;
    if (on?.strip) edits.push(api.mapToStrip(faces, on.texture, on.strip, { flip: on.flip, turn: on.turn, ...(on.lay ? { lay: on.lay } : { lay: 'like', scale: on.scale }) }));
    else if (r.texture) edits.push(api.applyTexture(faces, r.texture, { sources: await sourcesById({ host: () => h, readSources: this.deps.readSources }) }));
    edits.push(api.setFinish(faces, r.finish));
    // Core tells of the faces it left, such as those of flat paint.
    const laid = (notes: readonly string[]): string => [TEXT.surface.sheets.strips.laidLike(r.strip!.name), ...notes.filter((n) => / left as (it was|they were)/.test(n))].join(' ');
    const ok = await this.commit(TEXT.surface.finish.steps.fromFace, edits, { host: h, faces }, on?.strip ? laid : undefined);
    if (ok && on?.strip) noteMapped(h, on.texture);
    return ok;
  }
}

/** What the eyedropper reads from face `face` of part `part`, by the view's numbering: the texture it shows and its face fields, as setFinish takes them; null for none. */
export function readFace(d: api.Design, c: api.Companion, part: number, face: number): FaceRead | null {
  const on = { design: d, companion: c };
  const at = questions.drawnFaces(on, part, [face])[0];
  const got = at ? questions.faceRead(on, part, at.state, at.face) : null;
  if (!got) return null;
  const { texture, name, ...finish } = got;
  const sheet = stripsOn(on, texture);
  let placed: api.Placement | null = null;
  try {
    if (sheet && at) placed = api.placementOf(d, c, { part, ...(at.state === null ? {} : { state: at.state }), faces: [at.face] });
  } catch (err) {
    noAnswer('how a face lies on its strip', err);
  }
  const strip = sheet?.strips.find((s) => s.id === placed?.strip);
  return { texture, textureName: name, finish, ...(placed && strip ? { strip: { name: strip.name, placed } } : {}) };
}
