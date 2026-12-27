// SPDX-License-Identifier: MIT
// Make Lens (design 2026-12-14 §8.6): the picked parts become Light, Nav, Beacon or Strobe lenses, as the game's Make menu
// turns a part (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:3382-3419). The game draws all Light lenses in
// one color, all Beacons in one and all Strobes in one (OpenShoresMain@063e763
// src/lib/atom/entities/vehicles/dasc.cpp:3379-3423, 3614-3685), so when the ship has another of the kind in another color
// the user is asked; Nav lenses keep their own.
//
// Lens on the shelf (LensTool) has the four kinds and the color in the tool slot; the action opens the kinds as a menu, on every tab.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import type { SlotTool } from '../../frame/tool-slot';
import { lensChoices, type LensKind } from '../../model/edit-menus';
import { FloatingMenu } from '../../view/floating-menu';
import { partRows, rowOf } from '../../view/part-rows';
import { commitEditsOrReport, type WorkspaceContext } from '../../workspaces';
import { button, colorField, note, refilled, rgbOf, row } from './mark-tool';
import { VIEW_COLOURS, css } from '../../theme';

const P = api.PART_TYPES;

/** The types the game's Make menu turns into a lens. */
const TURNS: readonly number[] = [P.Hull, P.Mesh, P.Window, P.Decal, P.LightLens, P.HeadlightLens, P.NavLightLens, P.RotatingBeaconLens, P.StrobeLens];
const KIND_TYPE: Readonly<Record<LensKind, number>> = { light: P.LightLens, nav: P.NavLightLens, beacon: P.RotatingBeaconLens, strobe: P.StrobeLens };

export const lensParts = (d: api.Design, ids: readonly number[]): number[] => ids.filter((id) => TURNS.includes(rowOf(d, id)?.type ?? -1));

/** A lens's stored color: the QColor at the start of its own bytes (a spec byte, then alpha, red, green and blue, two bytes each). Null when it holds none. */
export function lensColor(part: api.Part | null): [number, number, number] | null {
  const s = part?.suffix;
  return s && s.length >= 11 && s[0] === 1 ? [s[3]!, s[5]!, s[7]!] : null;
}

/** Whether the ship has a lens of `kind`, beside `parts`, in another color than `color`. */
export function otherColor(d: api.Design, kind: LensKind, parts: readonly number[], color: readonly [number, number, number]): boolean {
  if (kind === 'nav') return false;
  return partRows(d).some((p) => p.type === KIND_TYPE[kind] && !parts.includes(p.id) && (lensColor(api.getPart(d, p.id))?.some((x, i) => x !== color[i]) ?? false));
}

/** The color and the menu, kept while the window is open. */
let color = css(VIEW_COLOURS.light);
const menu = new FloatingMenu();

export const closeLensMenu = (): void => menu.close();

async function make(ctx: WorkspaceContext, parts: readonly number[], kind: LensKind): Promise<void> {
  const t = TEXT.surface.marks.lens;
  const rgb = rgbOf(color);
  let matchOthers = false;
  if (otherColor(ctx.session.host.design, kind, parts, rgb)) {
    const answer = await window.drydock.ask({ message: t.ask(t.kinds[kind]), buttons: [t.all, t.only, TEXT.surface.marks.cancel], cancelId: 2 });
    if (answer === 2) return;
    matchOthers = answer === 0;
  }
  await commitEditsOrReport(ctx.session.host, TEXT.surface.marks.steps.lens, [api.makeLens(parts, kind, rgb, matchOthers ? { matchOthers } : {})], ctx.status);
}

/** The lens menu at `px` in the view, on the picked parts. */
export function openLensMenu(ctx: WorkspaceContext, px: readonly [number, number]): void {
  const parts = lensParts(ctx.session.host.design, ctx.selection.ids);
  menu.show(ctx.view.element, px, TEXT.surface.marks.lens.title, lensChoices(parts.length), (c) => void make(ctx, parts, c.id));
}

/**
 * Lens on the shelf, beside Mark and Panel Lines and with the same four calls. It takes no clicks from the view: other parts are
 * picked while its options, the color and a button for each kind, stand in the tool slot.
 */
export class LensTool {
  private readonly told = new Set<() => void>();
  private tool: SlotTool | null = null;

  constructor(private readonly ctx: WorkspaceContext) {}

  get active(): boolean {
    return this.tool !== null;
  }

  private parts(): number[] {
    return lensParts(this.ctx.session.host.design, this.ctx.selection.ids);
  }

  /** Why it can't open now (no picked part can become a lens), or null. */
  why(): string | null {
    return this.parts().length ? null : TEXT.surface.column.lens.needsPart;
  }

  open(): void {
    if (this.active) return;
    const { ctx } = this;
    const why = this.why();
    if (why !== null) return ctx.status(why, 'note');
    const element = document.createElement('div');
    element.className = 'surface-tool';
    const fill = (): void => refilled(element, () => this.rows());
    fill();
    const tool: SlotTool = {
      element,
      dispose: () => {
        if (this.tool !== tool) return;
        this.tool = null;
        this.tell();
      },
    };
    this.tool = tool;
    const { host } = ctx.session;
    ctx.slot.open('surface.lens', tool, (close) => [
      host.onChange(fill),
      ctx.selection.onChange(fill),
      ctx.session.onState(() => {
        if (ctx.session.host !== host) close();
      }),
    ]);
    this.tell();
  }

  putDown(): void {
    this.ctx.slot.closeOf(this.tool);
  }

  /** Calls `fn` when it opens or is put down; answers what stops it. */
  onChange(fn: () => void): () => void {
    this.told.add(fn);
    return () => void this.told.delete(fn);
  }

  private tell(): void {
    for (const fn of [...this.told]) fn();
  }

  private rows(): HTMLElement[] {
    const t = TEXT.surface.marks.lens;
    const d = this.ctx.session.host.design;
    const parts = this.parts();
    const kinds = document.createElement('div');
    kinds.className = 'lens-kinds';
    kinds.setAttribute('role', 'group');
    kinds.setAttribute('aria-label', t.title);
    for (const c of lensChoices(parts.length)) {
      const b = button(c.label, () => void make(this.ctx, this.parts(), c.id), c.why ?? '');
      b.dataset.lens = c.id;
      b.disabled = !c.enabled;
      kinds.append(b);
    }
    return [
      row(TEXT.surface.marks.color, colorField(color, (v) => (color = v))),
      note(t.title),
      kinds,
      note(t.note),
      ...(parts.some((id) => rowOf(d, id)?.type === P.Hull) ? [note(t.hull)] : []),
    ];
  }
}
