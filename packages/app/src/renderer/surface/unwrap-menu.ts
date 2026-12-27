// SPDX-License-Identifier: MIT
// U's Unwrap menu (Surface B Task 5, design 2026-12-14 §5.2): the same menu in the 3D view (Faces level or Parts level)
// and in the UV editor, on the Surface tab only (pre-flight ruling R24). Its entries: core's conformal Unwrap, Unwrap
// for Painting, the game's By Facing, By Face and Edges (ported, with Edges' sign fixed: the ledger's ruling), Project
// from View, the four projections placed by hand with a gizmo (projection-gizmo.ts), and Continue from Neighbors. On
// the Effects layer the game's own Effect Unwrap methods are the same three entries (ruling R21: core's unwrap on layer
// 'effect' ports EffectUnwrapByFacing, EffectUnwrapByFace and EffectUnwrapEdges); Unwrap for Painting and Continue from
// Neighbors lay the Base layer only and say so.
//
// Follow Strip stands under them while the design has a trim sheet: a second menu names its strips, and the faces are
// laid along the one chosen (mapToStrip), as the Sheet group's Map does.
//
// The game's Unwrap dialog defaults (texture size 2, angle tolerance 2°, align to grid on, axis 1,
// OpenShoresMain@1c4a45c src/lib/designer/spacecraft/appearance/ausctextureunwrapdlg.cpp:56-61) are core's defaults for
// By Facing, By Face and Edges (texture/unwrap.ts: sizeFt 2 when the faces give none, angleTolDeg 2; project.ts and
// edges-uv.ts: grid axis 1), so the menu sends none.
//
// After an action a small panel offers its options (Blender's Adjust Last Operation): Even out stretch, the density
// (Keep, Auto or px per foot) and the mirror rule for painting, the layer, and Keep look, shown only where the faces
// show authored pixels (core's hasAuthoredPixels, through faceTextures), on by default. Changing an option makes the
// same step again with the new options (the host's amend), so one undo still takes the whole action back.
//
// Prior art: Blender's UV Unwrap menu (U) and its Adjust Last Operation panel. Pitfalls kept off: an option re-running
// the action as a new undo step (amend, at the version the first step's reply gave); Keep look offered on a repeating
// texture or a library texture, which have nothing to keep; a menu item meant for the picked faces acting on whole
// parts unsaid (Parts level lays every face of the picked parts in every state, and the menu's tooltip says so).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { MenuChoice } from '../model/edit-menus';
import { FloatingMenu } from '../view/floating-menu';
import type { StatusFn } from '../status-message';
import { reportRefusal } from '../workspaces';
import { formatLength, parseLength } from '../units';
import type { Units } from '../../shared/ipc';
import { noAnswer } from '../core-log';
import { linkedEdits } from './linked-paint';
import { layNow, mapping, noteMapped, notesShown, stripSheets } from './sheets/strips';
import { mapNotes } from './sheets/trim-editor';

export type UnwrapItem = 'conformal' | 'painting' | 'facing' | 'face' | 'edges' | 'horizontal' | 'vertical' | 'view' | 'plane' | 'cylinder' | 'sphere' | 'box' | 'neighbors';
export type ProjectionKind = api.HandProjection['kind'];

/** The menu's entries, in its order. */
export const UNWRAP_ITEMS: readonly UnwrapItem[] = ['conformal', 'painting', 'facing', 'face', 'edges', 'horizontal', 'vertical', 'view', 'plane', 'cylinder', 'sphere', 'box', 'neighbors'];
/** The entries that start the projection gizmo. */
export const PROJECTION_ITEMS: readonly ProjectionKind[] = ['plane', 'cylinder', 'sphere', 'box'];
/** The entries that lay the Base layer only (core refuses them on Effects). */
const BASE_ONLY: readonly UnwrapItem[] = ['painting', 'neighbors'];
/** The entries a line goes above: the projections start at Project from View, then Continue from Neighbors. */
const LINE_ABOVE: readonly UnwrapItem[] = ['view', 'neighbors'];

/** The entry that opens the list of strips. */
const FOLLOW = 'strip';

const isProjection = (i: UnwrapItem): i is ProjectionKind => (PROJECTION_ITEMS as readonly string[]).includes(i);
/** The game's own methods: the dialog's Size, Angle tolerance (all but By Face), Align to grid and Axis apply. */
const GAME_METHODS: readonly UnwrapItem[] = ['facing', 'face', 'edges', 'horizontal', 'vertical'];

/**
 * The game's Unwrap dialog's defaults (OpenShoresMain@1c4a45c src/lib/designer/spacecraft/appearance/ausctextureunwrapdlg.cpp:56-61,
 * its rows :83-96): texture size 2, angle tolerance 2 degrees, align the texture's up to a grid axis on, axis Y (1).
 * The size is left to the faces' own (ruling R3) until the user types one; the game's 2 is then its starting text.
 */
export const GAME_DIALOG = { sizeFt: 2, angleTolDeg: 2, align: true, axis: 1 } as const;

/** The menu's entries on `layer`: the Base-only ones greyed on Effects with why; at Parts level every entry says it lays whole parts. */
export function unwrapChoices(layer: api.UvLayer, partsLevel = false): MenuChoice<UnwrapItem>[] {
  const t = TEXT.surface.uv.unwrap;
  return UNWRAP_ITEMS.map((id) => {
    const off = layer === 'effect' && BASE_ONLY.includes(id);
    return {
      id,
      label: t.items[id],
      enabled: !off,
      ...(off ? { why: t.baseOnly } : partsLevel ? { why: t.partsTip } : {}),
      ...(LINE_ABOVE.includes(id) ? { separator: true } : {}),
    };
  });
}

/** The options an action takes, as its panel shows them. */
export interface UnwrapSettings {
  /** Even out stretch (core's relax), conformal only. */
  relax: boolean;
  /** Painting's density: Keep (the faces' own px per foot now), Auto, or a typed px per foot. */
  density: 'keep' | 'auto' | number;
  /** Painting's mirror rule. */
  mirror: 'share' | 'own';
  layer: api.UvLayer;
  /** Keep the look on authored pixels: on by default where there is a look to keep. */
  keepLook: boolean;
  /** The game's methods and Project from View: feet a repeat, or null for the faces' own size (R3). */
  sizeFt: number | null;
  /** By Facing, Edges, Horizontally and Vertically: the dialog's angle tolerance, in degrees. */
  angleTolDeg: number;
  /** The game's methods: the dialog's Align to grid, and its axis (0 X, 1 Y, 2 Z). */
  align: boolean;
  axis: 0 | 1 | 2;
}

/** Which rows an action's panel shows: `authored`, whether the faces show authored pixels (faceTextures). */
export function optionRows(item: UnwrapItem, layer: api.UvLayer, authored: boolean): { relax: boolean; density: boolean; mirror: boolean; layer: boolean; keepLook: boolean; size: boolean; angle: boolean; align: boolean } {
  return {
    size: GAME_METHODS.includes(item) || item === 'view',
    angle: GAME_METHODS.includes(item) && item !== 'face',
    align: GAME_METHODS.includes(item),
    relax: item === 'conformal',
    density: item === 'painting',
    mirror: item === 'painting',
    layer: !BASE_ONLY.includes(item),
    // Keep look: only where the faces show authored pixels, on Base (core ignores it on Effects); painting and
    // neighbors make or continue a texture rather than move one.
    keepLook: authored && layer === 'base' && !BASE_ONLY.includes(item) && !isProjection(item),
  };
}

/** Whether the picked faces show authored pixels on Base: a picture or a stored image (api.faceTextures' authored). */
export function facesAuthored(d: api.Design, c: api.Companion, faces: readonly api.UvSelection[]): boolean {
  try {
    return api.faceTextures(d, c, faces).some((t) => t.authored);
  } catch (err) {
    noAnswer("the picked faces' textures", err);
    return false;
  }
}

/** The faces' own px per foot now (the median of their faces'), for painting's Keep; null when none measures. */
export function keptDensity(d: api.Design, c: api.Companion, faces: readonly api.UvSelection[]): number | null {
  let got: number[] = [];
  try {
    got = api.faceFigures(d, c, faces).flatMap((f) => (f.pxPerFt !== null && f.pxPerFt > 0 ? [f.pxPerFt] : []));
  } catch (err) {
    noAnswer("the picked faces' density", err);
    return null;
  }
  if (!got.length) return null;
  got.sort((a, b) => a - b);
  return got[got.length >> 1]!;
}

/** The density Auto aims at for the faces' parts (the hull's from boarding distance, a kit piece's from standing distance). */
export function targetOf(d: api.Design, c: api.Companion, faces: readonly api.UvSelection[]): number {
  try {
    return api.faceFigures(d, c, faces)[0]?.target ?? api.densityTarget('hull');
  } catch (err) {
    noAnswer('the density to aim at', err);
    return api.densityTarget('hull');
  }
}

/** What an action needs besides its options: the source images, the camera (Project from View), the faces' own density. */
export interface UnwrapExtras {
  sources?: api.SurfaceSources;
  view?: { eye: api.Vec3; right: api.Vec3; up: api.Vec3 };
  keptPxPerFt?: number | null;
  /** Whether the faces show authored pixels (Keep look is sent only then). */
  authored?: boolean;
}

/** The one edit action `item` (not a projection) makes on `faces` with `s`. */
export function unwrapEdit(item: Exclude<UnwrapItem, ProjectionKind>, faces: readonly api.UvSelection[], s: UnwrapSettings, x: UnwrapExtras = {}): api.Edit {
  const rows = optionRows(item, s.layer, x.authored ?? false);
  const density = s.density === 'keep' ? (x.keptPxPerFt ?? 'auto') : s.density;
  return api.unwrap(faces, {
    method: item,
    ...(rows.layer ? { layer: s.layer } : {}),
    ...(rows.relax ? { relax: s.relax } : {}),
    ...(rows.density ? { density } : {}),
    ...(rows.mirror ? { mirror: s.mirror } : {}),
    ...(rows.keepLook ? { keepLook: s.keepLook } : {}),
    ...(rows.size && s.sizeFt !== null ? { sizeFt: s.sizeFt } : {}),
    ...(rows.angle ? { angleTolDeg: s.angleTolDeg } : {}),
    ...(rows.align ? { alignAxis: s.align ? s.axis : null } : {}),
    ...(item === 'view' && x.view ? { view: x.view } : {}),
    ...(x.sources ? { sources: x.sources } : {}),
  });
}

/** What the menu works on and with: a host as the page's DocumentHost is, the status bar, the sources, the camera, the gizmo. */
export interface UnwrapMenuDeps {
  host(): {
    readonly design: api.Design;
    readonly companion: api.Companion;
    readonly lastVersion: number | null;
    edit(label: string, edits: readonly api.Edit[]): Promise<api.ChangeEvent | null>;
    amend(version: number, label: string, edits: readonly api.Edit[]): Promise<api.ChangeEvent | null | 'stale'>;
  };
  status: StatusFn;
  /** The texture list's source images, for keeping the look. */
  sources(): Promise<api.SurfaceSources>;
  /** Where the view looks from, and its right and up (Project from View). */
  camera(): { eye: api.Vec3; right: api.Vec3; up: api.Vec3 };
  /** Starts the projection gizmo on `faces`. */
  project(kind: ProjectionKind, faces: readonly api.UvSelection[], layer: api.UvLayer): void;
  /** The length unit the Size row shows (feet when left out). */
  units?(): Units;
  /** Shows the menu (FloatingMenu.show by default): tests read what it shows. */
  show?(parent: HTMLElement, px: readonly [number, number], title: string, choices: readonly MenuChoice<UnwrapItem>[], pick: (c: MenuChoice<UnwrapItem>) => void): void;
}

/** The action last run, which the panel's options make again. */
interface Last {
  item: Exclude<UnwrapItem, ProjectionKind>;
  faces: readonly api.UvSelection[];
  settings: UnwrapSettings;
  authored: boolean;
  kept: number | null;
  /** The density Auto aims at for the faces' parts (a typed density starts there). */
  target: number;
  view?: { eye: api.Vec3; right: api.Vec3; up: api.Vec3 };
  /** The version the step's reply gave: what each amend is asked at; null when the step changed nothing. */
  version: number | null;
}

export class UnwrapMenu {
  private readonly menu = new FloatingMenu();
  private panel: HTMLElement | null = null;
  private last: Last | null = null;
  /** The options a new action starts with: the defaults, or the ones last chosen this session for the same entry. */
  private defaults: UnwrapSettings = { relax: true, density: 'auto', mirror: 'share', layer: 'base', keepLook: true, sizeFt: null, angleTolDeg: GAME_DIALOG.angleTolDeg, align: GAME_DIALOG.align, axis: GAME_DIALOG.axis };
  /** Option changes run one after another (review M3): a quick second change waits for the first's amend. */
  private queue: Promise<unknown> = Promise.resolve();

  constructor(private readonly d: UnwrapMenuDeps) {}

  private units(): Units {
    return this.d.units?.() ?? 'ft';
  }

  /** Opens the menu at `px` in `parent` for `faces` on `layer`; `partsLevel` adds the whole-parts tooltip. */
  open(parent: HTMLElement, px: readonly [number, number], faces: readonly api.UvSelection[], layer: api.UvLayer, partsLevel = false): void {
    if (!faces.length) return this.d.status(TEXT.surface.uv.noFaces);
    this.closePanel();
    const choices: MenuChoice<UnwrapItem | typeof FOLLOW>[] = unwrapChoices(layer, partsLevel);
    const strips = layer === 'base' && stripSheets(this.d.host()).length > 0;
    if (strips) choices.push({ id: FOLLOW, label: TEXT.surface.sheets.followStrip, enabled: true, separator: true });
    const pick = (c: MenuChoice<UnwrapItem | typeof FOLLOW>): void => {
      if (c.id === FOLLOW) this.followStrip(parent, px, faces);
      else void this.choose(c.id, faces, layer, parent, px);
    };
    this.show(parent, px, TEXT.surface.uv.unwrapMenu, choices, pick);
  }

  private show<T extends string>(parent: HTMLElement, px: readonly [number, number], title: string, choices: readonly MenuChoice<T>[], pick: (c: MenuChoice<T>) => void): void {
    if (this.d.show) this.d.show(parent, px, title, choices as unknown as MenuChoice<UnwrapItem>[], pick as unknown as (c: MenuChoice<UnwrapItem>) => void);
    else this.menu.show(parent, px, title, choices, pick);
  }

  /** The strips of the design's trim sheets; the one chosen takes the faces, flipped and turned as set in the Sheet group. */
  private followStrip(parent: HTMLElement, px: readonly [number, number], faces: readonly api.UvSelection[]): void {
    const h = this.d.host();
    const sheets = stripSheets(h);
    const choices = sheets.flatMap((s) => s.strips.map((x) => ({ id: `${s.texture.id} ${x.id}`, label: sheets.length > 1 ? `${s.texture.name}: ${x.name}` : x.name, enabled: true })));
    this.show(parent, px, TEXT.surface.sheets.followStrip, choices, (c) => {
      const s = sheets.find((x) => c.id.startsWith(`${x.texture.id} `));
      const strip = s?.strips.find((x) => c.id === `${s.texture.id} ${x.id}`);
      if (!s || !strip || h !== this.d.host()) return;
      mapping.last = { texture: s.texture.id, strip: strip.id };
      const edits = linkedEdits(h.companion, [api.mapToStrip(faces, s.texture.id, strip.id, layNow())]);
      void h.edit(TEXT.surface.sheets.steps.map(strip.name), edits).then(
        (change) => {
          noteMapped(h, s.texture.id);
          const notes = notesShown(h, edits, change?.notes ?? []);
          if (notes.length) this.d.status(mapNotes(notes, this.units()), 'note', notes.join('; '));
        },
        (err) => reportRefusal(err, this.d.status),
      );
    });
  }

  /** The settings of the action last run (its panel's), or null. */
  get settings(): UnwrapSettings | null {
    return this.last ? { ...this.last.settings } : null;
  }

  /** The panel showing now, or null. */
  get options(): HTMLElement | null {
    return this.panel;
  }

  /**
   * Runs entry `item` on `faces` on `layer`: a projection starts the gizmo; the rest make one step, then show the panel
   * at `px` in `parent` (when given). True when a step was made or the gizmo started.
   */
  async choose(item: UnwrapItem, faces: readonly api.UvSelection[], layer: api.UvLayer, parent?: HTMLElement, px?: readonly [number, number]): Promise<boolean> {
    if (isProjection(item)) {
      this.d.project(item, faces, layer);
      return true;
    }
    if (layer === 'effect' && BASE_ONLY.includes(item)) {
      this.d.status(TEXT.surface.uv.unwrap.baseOnly, 'problem');
      return false;
    }
    const h = this.d.host();
    const settings: UnwrapSettings = { ...this.defaults, layer };
    const authored = facesAuthored(h.design, h.companion, faces);
    const kept = item === 'painting' ? keptDensity(h.design, h.companion, faces) : null;
    const target = item === 'painting' ? targetOf(h.design, h.companion, faces) : api.densityTarget('hull');
    const last: Last = { item, faces, settings, authored, kept, target, ...(item === 'view' ? { view: this.d.camera() } : {}), version: null };
    const label = TEXT.surface.uv.steps.unwrapBy(TEXT.surface.uv.unwrap.items[item]);
    let change: api.ChangeEvent | null;
    try {
      change = await h.edit(label, linkedEdits(h.companion, [await this.editOf(last)]));
    } catch (err) {
      reportRefusal(err, this.d.status);
      return false;
    }
    // Another design opened while the step was made: no panel for it there.
    if (h !== this.d.host()) return true;
    // Core tells of the faces it found no neighbor for.
    const alone = item === 'neighbors' ? change?.notes?.find((n) => / kept (its|their) UVs/.test(n)) : undefined;
    if (alone !== undefined || (item === 'neighbors' && change === null)) this.d.status(TEXT.surface.uv.unwrap.noNeighbors, 'note', alone);
    last.version = change === null ? null : h.lastVersion;
    this.last = last;
    if (parent && px) this.showPanel(parent, px);
    return true;
  }

  /**
   * Changes option `key` of the action last run to `value` and makes its step again with it, in the same undo step
   * (amend). A refusal leaves the step as it was and the option as it was. False when there is nothing to change, the
   * step is no longer the last one ('stale': the panel closes), or core refused.
   */
  set<K extends keyof UnwrapSettings>(key: K, value: UnwrapSettings[K]): Promise<boolean> {
    const run = this.queue.then(() => this.setNow(key, value));
    this.queue = run.catch(() => undefined);
    return run;
  }

  private async setNow<K extends keyof UnwrapSettings>(key: K, value: UnwrapSettings[K]): Promise<boolean> {
    const last = this.last;
    if (!last || last.version === null) return false;
    const next: Last = { ...last, settings: { ...last.settings, [key]: value } };
    const h = this.d.host();
    const label = TEXT.surface.uv.steps.unwrapBy(TEXT.surface.uv.unwrap.items[last.item]);
    let r: api.ChangeEvent | null | 'stale';
    try {
      r = await h.amend(last.version, label, linkedEdits(h.companion, [await this.editOf(next)]));
    } catch (err) {
      reportRefusal(err, this.d.status);
      this.refreshPanel();
      return false;
    }
    if (r === 'stale') {
      this.closePanel();
      this.last = null;
      return false;
    }
    if (this.last !== last) return true; // forgotten meanwhile
    next.version = r === null ? last.version : h.lastVersion;
    this.last = next;
    // The options chosen carry to the next action, as Blender keeps an operator's last options.
    this.defaults = { ...this.defaults, ...(key === 'layer' ? {} : { [key]: value }) };
    this.refreshPanel();
    return true;
  }

  private async editOf(l: Last): Promise<api.Edit> {
    const rows = optionRows(l.item, l.settings.layer, l.authored);
    const sources = rows.keepLook && l.settings.keepLook ? await this.d.sources() : undefined;
    return unwrapEdit(l.item, l.faces, l.settings, { authored: l.authored, keptPxPerFt: l.kept, ...(l.view ? { view: l.view } : {}), ...(sources ? { sources } : {}) });
  }

  // ---------------------------------------------------------------- the panel

  private showPanel(parent: HTMLElement, px: readonly [number, number]): void {
    this.closePanel();
    const el = document.createElement('div');
    el.className = 'floating-menu unwrap-options';
    el.setAttribute('role', 'dialog');
    el.style.left = `${Math.round(px[0])}px`;
    el.style.top = `${Math.round(px[1])}px`;
    parent.append(el);
    this.panel = el;
    this.refreshPanel();
  }

  private refreshPanel(): void {
    const el = this.panel;
    const l = this.last;
    if (!el || !l) return;
    const t = TEXT.surface.uv.unwrap;
    const rows = optionRows(l.item, l.settings.layer, l.authored);
    const head = document.createElement('div');
    head.className = 'fm-title';
    head.textContent = `${t.options}: ${t.items[l.item]}`;
    head.title = t.optionsTip;
    const kids: HTMLElement[] = [head];
    const row = (name: string, label: string, tip: string, input: HTMLElement): void => {
      const r = document.createElement('label');
      r.className = 'fm-row';
      r.dataset.option = name;
      r.title = tip;
      const span = document.createElement('span');
      span.textContent = label;
      r.append(span, input);
      kids.push(r);
    };
    const check = (name: keyof UnwrapSettings, on: boolean): HTMLInputElement => {
      const i = document.createElement('input');
      i.type = 'checkbox';
      i.checked = on;
      i.dataset.field = name;
      i.addEventListener('change', () => void this.set(name, i.checked as never));
      return i;
    };
    const select = (name: keyof UnwrapSettings, value: string, options: readonly [string, string][], to: (v: string) => unknown): HTMLSelectElement => {
      const s = document.createElement('select');
      s.dataset.field = name;
      for (const [v, text] of options) {
        const o = document.createElement('option');
        o.value = v;
        o.textContent = text;
        s.append(o);
      }
      s.value = value;
      s.addEventListener('change', () => void this.set(name, to(s.value) as never));
      return s;
    };
    if (rows.relax) row('relax', t.relax, t.relaxTip, check('relax', l.settings.relax));
    if (rows.density) {
      const d = l.settings.density;
      const box = document.createElement('span');
      const kind = select('density', typeof d === 'number' ? 'px' : d, [['keep', t.densities.keep], ['auto', t.densities.auto], ['px', t.densities.px]], (v) => (v === 'px' ? Math.round(l.kept ?? l.target) : v));
      box.append(kind);
      if (typeof d === 'number') {
        const n = document.createElement('input');
        n.type = 'text';
        n.value = String(d);
        n.dataset.field = 'densityPx';
        n.addEventListener('change', () => {
          const v = Number(n.value);
          if (Number.isFinite(v) && v > 0) void this.set('density', v);
          else n.value = String(d);
        });
        box.append(n);
      }
      row('density', t.density, t.densityTip, box);
    }
    if (rows.size) {
      const n = document.createElement('input');
      n.type = 'text';
      n.dataset.field = 'sizeFt';
      n.placeholder = t.sizeOwn;
      n.value = l.settings.sizeFt === null ? '' : formatLength(l.settings.sizeFt, this.units());
      n.addEventListener('change', () => {
        if (n.value.trim() === '') return void this.set('sizeFt', null);
        const v = parseLength(n.value, this.units());
        if (v !== null && v > 0) void this.set('sizeFt', v);
        else n.value = l.settings.sizeFt === null ? '' : formatLength(l.settings.sizeFt, this.units());
      });
      row('sizeFt', t.size, t.sizeTip, n);
    }
    if (rows.angle) {
      const n = document.createElement('input');
      n.type = 'text';
      n.dataset.field = 'angleTolDeg';
      n.value = String(l.settings.angleTolDeg);
      n.addEventListener('change', () => {
        const v = Number(n.value.replace(/°/g, '').trim());
        if (Number.isFinite(v) && v >= 0 && v <= 180) void this.set('angleTolDeg', v);
        else n.value = String(l.settings.angleTolDeg);
      });
      row('angleTolDeg', t.angle, t.angleTip, n);
    }
    if (rows.align) {
      row('align', t.align, t.alignTip, check('align', l.settings.align));
      row('axis', t.axis, t.alignTip, select('axis', String(l.settings.axis), [['0', 'X'], ['1', 'Y'], ['2', 'Z']], (v) => Number(v) as 0 | 1 | 2));
    }
    if (rows.mirror) row('mirror', t.mirror, t.mirrorTip, select('mirror', l.settings.mirror, [['share', t.mirrors.share], ['own', t.mirrors.own]], (v) => v));
    if (rows.layer) row('layer', t.layer, TEXT.surface.uv.layerTip, select('layer', l.settings.layer, [['base', TEXT.surface.uv.layers.base], ['effect', TEXT.surface.uv.layers.effect]], (v) => v));
    if (rows.keepLook) row('keepLook', t.keepLook, t.keepLookTip, check('keepLook', l.settings.keepLook));
    const done = document.createElement('button');
    done.type = 'button';
    done.textContent = t.close;
    done.addEventListener('click', () => this.closePanel());
    kids.push(done);
    el.replaceChildren(...kids);
  }

  /** Puts the panel away (the step stays). */
  closePanel(): void {
    this.panel?.remove();
    this.panel = null;
  }

  close(): void {
    this.menu.close();
    this.closePanel();
  }

  /** Another design opened: the menu and panel close, and the action last run can't be made again on it. */
  forget(): void {
    this.close();
    this.last = null;
  }
}
