// SPDX-License-Identifier: MIT
// The Panel Lines tool of the Surface tab (design 2026-12-14 §8.3): click points over the hull, snapping to corners and
// edges; Enter or a double click ends a line. With picked panel lines, new lines join them and their points drag. The same
// points make the outline of Copy hull area to decal (the game's decal jig, OpenShoresMain@063e763
// src/lib/data/designs/auscparts.cpp:2247-2259). The preview asks core's previewPanelLines at most once a frame, with the
// look and mirror the edit then takes.
//
// Prior art: the pen tool of drawing programs: click points, Enter ends, Esc drops, Backspace takes the last point back.
import type * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { ctrlHeld } from '../../../shared/keys';
import { TEXT } from '../../../shared/text';
import { seamTarget } from '../seam-menu';
import { DOUBLE_MS } from '../../mouse-map';
import { formatLength, parseLength } from '../../units';
import { isClick } from '../../view/navigation';
import { commitEditsOrReport, type WorkspaceContext } from '../../workspaces';
import { button, checkField, colorField, dotsObject, lineObject, mirrorFor, note, PLAIN_COLOR, REFUSED_COLOR, rgbOf, row, selectField, textField, ViewTool, type Plane, type Px } from './mark-tool';
import { VIEW_COLOURS, css } from '../../theme';

/** How near a network's point a press takes it, px. */
const GRAB_PX = 8;

interface LineOptions {
  mode: 'lines' | 'area';
  /** Null: core's width for the hull. */
  inkFt: number | null;
  opacity: number;
  color: string;
  /** Null follows the part's live symmetry. */
  mirror: boolean | null;
}

const kept: LineOptions = { mode: 'lines', inkFt: null, opacity: 0.25, color: css(VIEW_COLOURS.black), mirror: null };

type Network = NonNullable<NonNullable<api.Companion['surface']>['lines']>[string];
type Look = api.LineLook & { mirror?: Plane };

const hexOf = (c: readonly number[]): string => `#${c.map((x) => x.toString(16).padStart(2, '0')).join('')}`;
const near = (a: number, b: number): boolean => Math.abs(a - b) <= 1e-6 * Math.max(Math.abs(b), 1e-3);
/** A network's look alone, to tell when it is another. */
const lookOf = (part: number, net: Network): string => JSON.stringify([part, net.inkFt, net.opacity, net.color, net.mirror ?? null]);

/**
 * Whether a line drawn with the settings `o` goes on with network `net`: where one says something else, the line starts a network of
 * its own. A width or a mirror left to Drydock is the network's. `mirror`: the plane `o` comes to on the part the line starts on.
 */
export function goesOn(o: Omit<LineOptions, 'mode'>, net: Pick<Network, 'inkFt' | 'opacity' | 'color' | 'mirror'>, mirror: Plane | undefined): boolean {
  const plane = o.mirror === null || (mirror === undefined) === (net.mirror === undefined) && (!mirror || !net.mirror || (mirror.axis === net.mirror.axis && near(mirror.at, net.mirror.at)));
  return (o.inkFt === null || near(o.inkFt, net.inkFt)) && near(o.opacity, net.opacity) && o.color.toLowerCase() === hexOf(net.color) && plane;
}

/** The one picked part that is a panel line network, or null. */
export function pickedNetwork(ctx: WorkspaceContext): { part: number; net: Network } | null {
  const [part, ...more] = ctx.selection.ids;
  const net = part === undefined || more.length ? undefined : ctx.session.host.companion.surface?.lines?.[String(part)];
  return net ? { part: part!, net } : null;
}

/** editPanelLines on a network, asking first when its strips were cut by hand (its face count is not the record's). */
export async function editLines(ctx: WorkspaceContext, part: number, patch: api.LinesPatch): Promise<void> {
  const t = TEXT.surface.marks;
  const net = ctx.session.host.companion.surface?.lines?.[String(part)];
  if (!net) return;
  let send = patch;
  if (api.facesOf(ctx.session.host.design, part).length !== net.faces) {
    if ((await window.drydock.ask({ message: t.rebuildAsk, buttons: [t.rebuild, t.cancel], cancelId: 1 })) !== 0) return;
    send = { ...patch, rebuild: true };
  }
  await commitEditsOrReport(ctx.session.host, t.steps.editLines, [api.editPanelLines(part, send)], ctx.status);
}

/** Panel lines along the edges picked in edit mode. */
export async function linesFromEdges(ctx: WorkspaceContext): Promise<void> {
  const t = TEXT.surface.marks;
  const view = ctx.view;
  const target = seamTarget({ on: view.edit.on, part: view.edit.part, selection: view.edit.selection, design: ctx.session.host.design, faces: [] });
  if (!target.edges.length) return ctx.status(t.needEdges, 'problem');
  const mirror = target.part === null ? undefined : mirrorFor(ctx.session.host.companion, target.part, kept.mirror);
  const look = { ...(kept.inkFt === null ? {} : { inkFt: kept.inkFt }), opacity: kept.opacity, color: rgbOf(kept.color), ...(mirror ? { mirror } : {}) };
  await commitEditsOrReport(ctx.session.host, t.steps.lines, [api.addPanelLines({ edges: target.edges }, look)], ctx.status);
}

/** Whether the settings say nothing else than a network has, whatever part the next line starts on. */
const agrees = (net: Network): boolean => goesOn({ ...kept, mirror: null }, net, undefined) && (kept.mirror === null || kept.mirror === (net.mirror !== undefined));

export class LineTool extends ViewTool {
  protected readonly slotId = 'surface.lines';
  private points: { at: api.Vec3; part: number }[] = [];
  private last: { px: Px; at: number } | null = null;
  /** A network point under a drag: its number and where it is now. */
  private moving: { point: number; to: api.Vec3 | null } | null = null;
  private busy = false;
  /** The picked network the settings were last held against, by its look. */
  private seen: string | null = null;

  open(mode: LineOptions['mode'] = kept.mode): void {
    if (kept.mode !== mode) this.points = [];
    kept.mode = mode;
    if (this.active) this.refresh();
    else this.start();
  }

  protected override dropped(): void {
    this.points = [];
    this.moving = null;
    this.last = null;
    this.seen = null;
  }

  /** Panel lines just picked, or with another look now: the settings become theirs, so that the next line joins them and the panel says how. */
  private follow(): void {
    const picked = pickedNetwork(this.ctx);
    const now = picked && lookOf(picked.part, picked.net);
    if (now === this.seen) return;
    this.seen = now;
    if (!picked || agrees(picked.net)) return;
    const { inkFt, opacity, color } = picked.net;
    Object.assign(kept, { inkFt: kept.inkFt === null ? null : inkFt, opacity, color: hexOf(color), mirror: null });
  }

  /** The picked network that a line from a point on `part` joins, or null when it starts one of its own. */
  private joined(part: number): ReturnType<typeof pickedNetwork> {
    const picked = kept.mode === 'lines' ? pickedNetwork(this.ctx) : null;
    return picked && goesOn(kept, picked.net, mirrorFor(this.ctx.session.host.companion, part, kept.mirror)) ? picked : null;
  }

  /** Where a click at `px` puts a point: on a part, snapped to a near corner or edge unless Ctrl is held. */
  private pointAt(px: Px): { at: api.Vec3; part: number } | null {
    const hit = this.hitAt(px);
    if (!hit) return null;
    const snapped = this.snapOff ? null : this.ctx.view.landAt(px, true);
    return { at: snapped ?? hit.point, part: hit.part };
  }

  private nearPoint(px: Px): number | null {
    const net = pickedNetwork(this.ctx)?.net;
    if (!net || kept.mode !== 'lines') return null;
    let best: number | null = null;
    let d = GRAB_PX;
    net.points.forEach((p, i) => {
      if (!this.ctx.view.viewport.inFront(p)) return;
      const [x, y] = this.ctx.view.viewport.project(p);
      const k = Math.hypot(x - px[0], y - px[1]);
      if (k <= d) {
        best = i;
        d = k;
      }
    });
    return best;
  }

  /** What core is asked and the edit takes beside the points. */
  private look(part: number): Look {
    const mirror = mirrorFor(this.ctx.session.host.companion, part, kept.mirror);
    return { ...(kept.inkFt === null ? {} : { inkFt: kept.inkFt }), opacity: kept.opacity, color: rgbOf(kept.color), ...(mirror ? { mirror } : {}) };
  }

  /** The look the preview is asked with: a joined line has its network's. */
  private shownLook(part: number): Look {
    const net = this.joined(part)?.net;
    return net ? { inkFt: net.inkFt, opacity: net.opacity, color: net.color, ...(net.mirror ? { mirror: net.mirror } : {}) } : this.look(part);
  }

  protected update(): void {
    const t = TEXT.surface.marks;
    const picked = kept.mode === 'lines' ? pickedNetwork(this.ctx) : null;
    const under = this.px ? this.pointAt(this.px) : null;
    const points = [...this.points.map((p) => p.at), ...(under && this.points.length ? [under.at] : [])];
    const out: THREE.Object3D[] = [];
    if (picked) out.push(dotsObject(picked.net.points, PLAIN_COLOR));
    let problem: string | null = null;
    try {
      if (this.moving?.to && picked) {
        const moved = picked.net.points.map((p, i) => (i === this.moving!.point ? this.moving!.to! : p));
        for (const line of picked.net.lines) out.push(lineObject(line.map((i) => moved[i]!), PLAIN_COLOR));
      } else if (kept.mode === 'area') {
        out.push(lineObject(points, PLAIN_COLOR, points.length > 2), dotsObject(points, PLAIN_COLOR));
      } else if (points.length > 1) {
        const { design, companion } = this.on();
        const r = api.previewPanelLines(design, companion, { points: [points] }, this.shownLook(this.points[0]!.part));
        problem = r.problem;
        const color = problem ? REFUSED_COLOR : PLAIN_COLOR;
        out.push(...(r.runs.length ? r.runs : [points]).map((run) => lineObject(run, color)), dotsObject(points, color));
      } else {
        out.push(dotsObject(under ? [under.at] : points, PLAIN_COLOR));
      }
    } catch (err) {
      this.draw([...out, lineObject(points, REFUSED_COLOR)]);
      return this.failed(err);
    }
    this.draw(out);
    this.say(problem ?? (kept.mode === 'area' ? t.areaHint : t.lineHint), problem ? 'problem' : 'plain');
  }

  protected click(px: Px): boolean {
    if (this.busy) return true;
    const t = TEXT.surface.marks;
    const now = performance.now();
    const twice = this.last !== null && now - this.last.at <= DOUBLE_MS && isClick(this.last.px, px);
    this.last = { px, at: now };
    if (twice && this.points.length) {
      this.last = null;
      void this.end();
      return true;
    }
    const hit = this.hitAt(px);
    if (!hit) {
      if (this.points.length) this.say(t.offHull, 'problem');
      return this.points.length > 0;
    }
    // With no line under way, a click on panel lines takes them; a click on one of the picked points starts a line there.
    const near = this.nearPoint(px);
    if (!this.points.length && near === null && kept.mode === 'lines' && this.ctx.session.host.companion.surface?.lines?.[String(hit.part)]) {
      this.ctx.selection.set([hit.part], true);
      return true;
    }
    const p = near === null ? this.pointAt(px)! : { at: pickedNetwork(this.ctx)!.net.points[near]!, part: hit.part };
    this.points.push(p);
    this.soon();
    return true;
  }

  /** Ends the line, or the outline: one step. */
  private async end(): Promise<void> {
    const t = TEXT.surface.marks;
    const points = this.points.map((p) => p.at);
    if (kept.mode === 'area' ? points.length < 3 : points.length < 2) return this.say(kept.mode === 'area' ? t.areaNeeds : t.lineNeeds, 'problem');
    const joined = this.joined(this.points[0]!.part);
    const before = new Set(Object.keys(this.ctx.session.host.companion.surface?.lines ?? {}));
    this.busy = true;
    try {
      const done =
        kept.mode === 'area'
          ? await this.commit(t.steps.area, () => api.copyToDecal([...new Set(this.points.map((p) => p.part))], points))
          : await this.commit(t.steps.lines, () => api.addPanelLines({ points: [points] }, joined ? { join: joined.part } : this.look(this.points[0]!.part)));
      if (!done || !this.active) return;
      this.points = [];
      // The new network is picked, so the next line in the same look joins it and the two meet as one.
      const made = Object.keys(this.ctx.session.host.companion.surface?.lines ?? {}).find((k) => !before.has(k));
      if (made !== undefined) this.ctx.selection.set([Number(made)], true);
      this.soon();
    } finally {
      this.busy = false;
    }
  }

  protected override key(e: KeyboardEvent): boolean {
    if (e.code === 'Enter' || e.code === 'NumpadEnter') {
      if (!this.points.length) return false;
      void this.end();
      return true;
    }
    if (e.code === 'Backspace' && this.points.length && !ctrlHeld(e)) {
      this.points.pop();
      this.soon();
      return true;
    }
    return false;
  }

  protected override escape(): boolean {
    if (!this.points.length) return false;
    this.points = [];
    this.soon();
    return true;
  }

  protected override dragging(): ReturnType<ViewTool['dragging']> {
    return {
      takes: (px) => !this.points.length && this.nearPoint(px) !== null,
      move: (a, b) => {
        const point = this.moving?.point ?? this.nearPoint(a);
        if (point === null) return;
        this.moving = { point, to: this.pointAt(b)?.at ?? this.moving?.to ?? null };
        this.soon();
      },
      end: (keep) => {
        const m = this.moving;
        this.moving = null;
        this.last = null;
        const picked = pickedNetwork(this.ctx);
        if (keep && m?.to && picked) void editLines(this.ctx, picked.part, { move: [{ point: m.point, to: m.to }] });
        this.soon();
      },
    };
  }

  protected rows(): HTMLElement[] {
    const t = TEXT.surface.marks;
    const units = this.ctx.units();
    this.follow();
    const set = (o: Partial<LineOptions>): void => {
      Object.assign(kept, o);
      this.refresh();
    };
    const title = document.createElement('div');
    title.className = 'fm-title';
    title.textContent = t.lineTool;
    const out: HTMLElement[] = [
      title,
      row(t.mode, selectField('mode', kept.mode, Object.entries(t.modes), (v) => this.open(v as LineOptions['mode']))),
    ];
    if (kept.mode === 'area') return [...out, note(t.areaHint)];
    const ink = textField('ink', kept.inkFt === null ? '' : formatLength(kept.inkFt, units, 3), (v) => {
      const ft = parseLength(v, units);
      set({ inkFt: v.trim() && ft !== null && ft > 0 ? ft : null });
    });
    const net = pickedNetwork(this.ctx)?.net;
    ink.placeholder = net ? formatLength(net.inkFt, units, 3) : t.inkAuto;
    const part = this.ctx.selection.ids[0];
    const mirrored = kept.mirror ?? (net ? net.mirror !== undefined : part !== undefined && this.ctx.session.host.companion.symmetry[String(part)] !== undefined);
    out.push(
      row(t.ink, ink),
      row(t.opacity, textField('opacity', String(kept.opacity), (v) => set(v.trim() && Number(v) >= 0 && Number(v) <= 1 ? { opacity: Number(v) } : {}))),
      row(t.color, colorField(kept.color, (v) => set({ color: v }))),
      row(t.mirror, checkField('mirror', mirrored, (v) => set({ mirror: v }))),
      button(t.fromEdges, () => void linesFromEdges(this.ctx)),
    );
    if (net && !agrees(net)) out.push(note(t.ownNetwork));
    return out;
  }
}

/** The picked panel lines' ink width, opacity and color, and a button to remove each line, for the Sheet group. */
export function lineRows(ctx: WorkspaceContext): HTMLElement[] {
  const t = TEXT.surface.marks;
  const picked = pickedNetwork(ctx);
  if (!picked) return [];
  const { part, net } = picked;
  const units = ctx.units();
  const change = (patch: api.LinesPatch): void => void editLines(ctx, part, patch);
  const hex = hexOf(net.color);
  return [
    note(t.network),
    row(t.ink, textField('net-ink', formatLength(net.inkFt, units, 3), (v) => {
      const ft = parseLength(v, units);
      if (ft !== null && ft > 0) change({ inkFt: ft });
    })),
    row(t.opacity, textField('net-opacity', String(net.opacity), (v) => {
      if (v.trim() && Number(v) >= 0 && Number(v) <= 1) change({ opacity: Number(v) });
    })),
    row(t.color, colorField(hex, (v) => change({ color: rgbOf(v) }))),
    ...net.lines.map((_line, i) => button(t.removeLine(i + 1), () => change({ remove: [i] }))),
  ];
}
