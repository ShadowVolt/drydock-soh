// SPDX-License-Identifier: MIT
// Ctrl+P in the UV editor: Pack islands (Surface B Task 5, design 2026-12-14 §5.2). One packIslands on the faces the
// editor shows, as one step, then a small panel with its options (Density Uniform or Keep, Turn islands, Separate
// overlapping islands, Keep look where the faces show authored pixels) and the figures before and after: the share of the picture no island covers, the
// texels per foot, the picture's size and its memory (the worker's uvIslands answer, read before the step and after
// it, as the editor's own line reads them, pre-flight ruling R22). Changing an option makes the same step again with
// it (the host's amend), so one undo still takes the pack back.
//
// Prior art: Blender's Pack Islands (Ctrl+P in the UV editor) with its Adjust Last Operation panel (rotate, margin,
// scale), and UV packers' fill readouts. Effect islands aren't packed: an effect's frame repeats (core refuses it), and
// the menu says so before asking.
import * as api from '@drydock-soh/core/api';
import type { UvIslandsAnswer } from '../../shared/doc-protocol';
import { TEXT } from '../../shared/text';
import { grouped } from '../status-budget';
import type { StatusFn } from '../status-message';
import { reportRefusal } from '../workspaces';
import { paletteRow } from './palette-pictures';
import { linkedEdits } from './linked-paint';
import { pickedMeshes } from './picked-meshes';
import { facesAuthored } from './unwrap-menu';
import { islandFigures } from './uv-editor';

/** Pack's options, as its panel shows them. */
export interface PackSettings {
  density: 'uniform' | 'keep';
  rotate: boolean;
  keepLook: boolean;
  /** Islands that overlap are set apart (packIslands' overlaps 'separate'); off keeps them together, as mirrored faces share texels. */
  separate: boolean;
}

/** One side of the figures line: unused share, texels per foot, the picture's size, its memory. */
export interface PackFigures {
  waste: number | null;
  pxPerFt: number | null;
  sheet: readonly [number, number] | null;
  bytes: number;
}

/** The figures in words (TEXT.surface.uv.pack.figure). */
export function packFiguresText(f: PackFigures): string {
  const u = TEXT.surface.uv;
  return u.pack.figure(
    f.waste === null ? u.noWaste : u.waste((f.waste * 100).toFixed(1)),
    f.pxPerFt === null ? u.noDensity : u.density(f.pxPerFt.toFixed(1)),
    f.sheet ? u.pack.sheet(f.sheet[0], f.sheet[1]) : u.pack.noSheet,
    grouped(f.bytes),
  );
}

/** The picture size of the first picked face's slot, or null (a library texture). */
export function sheetOf(d: api.Design, faces: readonly api.UvSelection[]): [number, number] | null {
  const s = faces[0];
  if (!s) return null;
  const i = Array.isArray(s.faces) ? s.faces[0] : 0;
  // The slot the face shows: its stored texture index's low four bits, as the view and core read it (review M4).
  const slot = pickedMeshes(d, [{ part: s.part, ...(s.state === undefined ? {} : { state: s.state }), faces: [i ?? 0] }])[0]?.slots[0];
  const size = slot === undefined ? null : paletteRow(d, slot)?.size;
  return size ? [size[0], size[1]] : null;
}

export interface PackMenuDeps {
  host(): {
    readonly design: api.Design;
    readonly companion: api.Companion;
    readonly lastVersion: number | null;
    edit(label: string, edits: readonly api.Edit[]): Promise<api.ChangeEvent | null>;
    amend(version: number, label: string, edits: readonly api.Edit[]): Promise<api.ChangeEvent | null | 'stale'>;
    uvIslands(faces: readonly api.UvSelection[], layer: api.UvLayer): Promise<UvIslandsAnswer>;
  };
  status: StatusFn;
  sources(): Promise<api.SurfaceSources>;
}

interface Last {
  faces: readonly api.UvSelection[];
  settings: PackSettings;
  authored: boolean;
  version: number | null;
  before: PackFigures;
  after: PackFigures | null;
}

export class PackMenu {
  private panel: HTMLElement | null = null;
  private last: Last | null = null;
  private defaults: PackSettings = { density: 'uniform', rotate: true, keepLook: true, separate: false };
  /** Option changes run one after another (review M3): a quick second change waits for the first's amend. */
  private queue: Promise<unknown> = Promise.resolve();

  constructor(private readonly d: PackMenuDeps) {}

  /** The figures line now ("Before: …  After: …"), or null before a pack. */
  get line(): string | null {
    const l = this.last;
    if (!l) return null;
    const p = TEXT.surface.uv.pack;
    return [p.before(packFiguresText(l.before)), ...(l.after ? [p.after(packFiguresText(l.after))] : [])].join('  ');
  }

  get settings(): PackSettings | null {
    return this.last ? { ...this.last.settings } : null;
  }

  get options(): HTMLElement | null {
    return this.panel;
  }

  /** The figures of `faces` as the design is now: the worker's islands, waste and bytes; null when it can't say. */
  private async figures(faces: readonly api.UvSelection[], h = this.d.host()): Promise<PackFigures | null> {
    const a = await h.uvIslands(faces, 'base');
    if (!a.ok) return null;
    return { waste: a.waste, pxPerFt: islandFigures(a.islands).pxPerFt, sheet: sheetOf(h.design, faces), bytes: a.bytes };
  }

  /**
   * Ctrl+P on `faces` (the editor's) on `layer`: one packIslands as one step, its figures before and after, and the
   * panel at `px` in `parent` when given. True when the step was made.
   */
  async run(faces: readonly api.UvSelection[], layer: api.UvLayer, parent?: HTMLElement, px?: readonly [number, number]): Promise<boolean> {
    if (!faces.length) {
      this.d.status(TEXT.surface.uv.noFaces);
      return false;
    }
    if (layer === 'effect') {
      this.d.status(TEXT.surface.uv.pack.effects, 'problem');
      return false;
    }
    const h = this.d.host();
    const authored = facesAuthored(h.design, h.companion, faces);
    const before = (await this.figures(faces, h)) ?? { waste: null, pxPerFt: null, sheet: sheetOf(h.design, faces), bytes: 0 };
    const last: Last = { faces, settings: { ...this.defaults }, authored, version: null, before, after: null };
    let change: api.ChangeEvent | null;
    try {
      change = await h.edit(TEXT.surface.uv.pack.step, linkedEdits(h.companion, [await this.editOf(last)]));
    } catch (err) {
      reportRefusal(err, this.d.status);
      return false;
    }
    last.version = change === null ? null : h.lastVersion;
    last.after = await this.figures(faces, h);
    // Another design opened while the step was made or measured: no panel for it there.
    if (h !== this.d.host()) return true;
    this.last = last;
    if (parent && px) this.showPanel(parent, px);
    this.d.status(this.line!);
    return true;
  }

  /** Changes option `key` and makes the pack again in the same undo step (amend); its figures after are read again. */
  set<K extends keyof PackSettings>(key: K, value: PackSettings[K]): Promise<boolean> {
    const run = this.queue.then(() => this.setNow(key, value));
    this.queue = run.catch(() => undefined);
    return run;
  }

  private async setNow<K extends keyof PackSettings>(key: K, value: PackSettings[K]): Promise<boolean> {
    const last = this.last;
    if (!last || last.version === null) return false;
    const next: Last = { ...last, settings: { ...last.settings, [key]: value } };
    const h = this.d.host();
    let r: api.ChangeEvent | null | 'stale';
    try {
      r = await h.amend(last.version, TEXT.surface.uv.pack.step, linkedEdits(h.companion, [await this.editOf(next)]));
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
    next.version = r === null ? last.version : h.lastVersion;
    next.after = await this.figures(next.faces, h);
    if (this.last !== last) return true; // forgotten meanwhile
    this.last = next;
    this.defaults = { ...this.defaults, [key]: value };
    this.refreshPanel();
    this.d.status(this.line!);
    return true;
  }

  private async editOf(l: Last): Promise<api.Edit> {
    const keep = l.authored && l.settings.keepLook;
    return api.packIslands(l.faces, { density: l.settings.density, rotate: l.settings.rotate, ...(l.settings.separate ? { overlaps: 'separate' as const } : {}), ...(l.authored ? { keepLook: l.settings.keepLook } : {}), ...(keep ? { sources: await this.d.sources() } : {}) });
  }

  private showPanel(parent: HTMLElement, px: readonly [number, number]): void {
    this.closePanel();
    const el = document.createElement('div');
    el.className = 'floating-menu unwrap-options pack-options';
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
    const p = TEXT.surface.uv.pack;
    const head = document.createElement('div');
    head.className = 'fm-title';
    head.textContent = p.title;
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
    const density = document.createElement('select');
    density.dataset.field = 'density';
    for (const v of ['uniform', 'keep'] as const) {
      const o = document.createElement('option');
      o.value = v;
      o.textContent = p.densities[v];
      density.append(o);
    }
    density.value = l.settings.density;
    density.addEventListener('change', () => void this.set('density', density.value as PackSettings['density']));
    row('density', p.density, p.densityTip, density);
    const check = (name: 'rotate' | 'keepLook' | 'separate', on: boolean): HTMLInputElement => {
      const i = document.createElement('input');
      i.type = 'checkbox';
      i.checked = on;
      i.dataset.field = name;
      i.addEventListener('change', () => void this.set(name, i.checked));
      return i;
    };
    row('rotate', p.rotate, p.rotateTip, check('rotate', l.settings.rotate));
    row('separate', p.separate, p.separateTip, check('separate', l.settings.separate));
    if (l.authored) row('keepLook', TEXT.surface.uv.unwrap.keepLook, TEXT.surface.uv.unwrap.keepLookTip, check('keepLook', l.settings.keepLook));
    for (const text of [p.before(packFiguresText(l.before)), ...(l.after ? [p.after(packFiguresText(l.after))] : [])]) {
      const f = document.createElement('div');
      f.className = 'pack-figures';
      f.textContent = text;
      kids.push(f);
    }
    const done = document.createElement('button');
    done.type = 'button';
    done.textContent = TEXT.surface.uv.unwrap.close;
    done.addEventListener('click', () => this.closePanel());
    kids.push(done);
    el.replaceChildren(...kids);
  }

  closePanel(): void {
    this.panel?.remove();
    this.panel = null;
  }

  /** Another design opened: the panel closes, and the pack last made can't be made again on it. */
  forget(): void {
    this.closePanel();
    this.last = null;
  }
}
