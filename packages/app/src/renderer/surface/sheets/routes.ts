// SPDX-License-Identifier: MIT
// The two routes (design 2026-12-14 §7), Exterior and Interior, at the top of the Surface column, whose steps open the tools: one
// toolset, two named orders of work. In Materials the steps are a list of buttons; in Detailing, where the column has more to
// hold, the route is one line with its steps to choose from. The column suggests a route by what is picked and never holds
// anyone to it. SheetTools holds the Mark, Panel Lines and Lens tools for the page; mountSheetTools puts their buttons and the
// routes into the Surface tab.
import * as api from '@drydock-soh/core/api';
import type { ActionId } from '../../../shared/keys';
import { TEXT } from '../../../shared/text';
import { icon } from '../../icons';
import { frameStrips } from '../../model/model-workspace';
import { rowOf } from '../../view/part-rows';
import type { WorkspaceContext } from '../../workspaces';
import type { Half, SurfaceControl } from '../halves';
import { closeLensMenu, LensTool, openLensMenu } from './lens-menu';
import { lineRows, linesFromEdges, LineTool } from './line-tool';
import { ModDisplayTool, ModLightTool } from '../mod-surface-tools';
import { button, markRows, MarkTool, refilled, row, selectField, sheetParts, typedIn } from './mark-tool';

export type Route = 'exterior' | 'interior';

/** Placed from a prop library, or a Mesh in a room's group: core's is_kit_part (texture/auto_density.rs). */
function isKit(d: api.Design, c: api.Companion, id: number): boolean {
  if (Object.values(c.props?.placed ?? {}).some((p) => p.parts.some((x) => x.id === id))) return true;
  const r = rowOf(d, id);
  return r !== null && r.type === api.PART_TYPES.Mesh && !['', 'Hull', 'Post', 'Section'].includes(r.group.trim());
}

/** The route the picked parts suggest: all kit parts and props, Interior; all hull, Exterior; anything else, none. */
export function routeOf(d: api.Design, c: api.Companion, parts: readonly number[]): Route | null {
  if (!parts.length) return null;
  if (parts.every((id) => isKit(d, c, id))) return 'interior';
  const hull = (id: number): boolean => rowOf(d, id)?.type === api.PART_TYPES.Hull || rowOf(d, id)?.group.trim() === 'Hull';
  return parts.every(hull) ? 'exterior' : null;
}

type StepId = keyof typeof TEXT.surface.marks.routes.steps;
/** What a step opens: a group of the column, one of the tools here, an action, a new sheet's form, or the pane with the open texture's strips. */
export type Opens = { group: 'surface-finish' | 'surface-layers' } | { tool: 'marks' | 'decals' | 'lines' } | { action: ActionId } | { form: 'trim' | 'screen' } | { pane: true };

/** The steps of each route whose tools are there. Painting on the hull and Plan the sheet join the exterior when they are built. */
export const ROUTES: Readonly<Record<Route, readonly { id: StepId; opens: Opens }[]>> = {
  exterior: [
    { id: 'block', opens: { group: 'surface-finish' } },
    { id: 'unwrap', opens: { action: 'uv.unwrapMenu' } },
    { id: 'paint', opens: { group: 'surface-layers' } },
    { id: 'glow', opens: { group: 'surface-finish' } },
    { id: 'marks', opens: { tool: 'marks' } },
    { id: 'lines', opens: { tool: 'lines' } },
    { id: 'pack', opens: { action: 'uv.pack' } },
  ],
  interior: [
    { id: 'trim', opens: { form: 'trim' } },
    { id: 'map', opens: { pane: true } },
    { id: 'screens', opens: { form: 'screen' } },
    { id: 'decals', opens: { tool: 'decals' } },
    { id: 'pack', opens: { action: 'uv.pack' } },
  ],
};

/** The route the user chose, kept while the window is open; null follows the pick. */
let chosen: Route | null = null;

/** The half of the tab a step works in. */
export const halfOf = (o: Opens): Half => ('group' in o && o.group === 'surface-finish' ? 'materials' : 'detailing');

export interface SheetPlaces {
  /** The Surface tab's right column: the route list goes at its top. */
  readonly column: HTMLElement;
  /** The body of the group for the picked marks and panel lines. */
  readonly marks: HTMLElement;
  /** Turns the tab to the half a step needs. */
  turnTo(half: Half): void;
  /** Opens the form of a new trim sheet or display. */
  openForm(which: 'trim' | 'screen'): void;
  /** Opens the pane. */
  openPane(): void;
}

/** The Mark, Panel Lines, Lens, Mod Display and Mod Light tools and what their actions run: they work without the panel. */
export class SheetTools {
  readonly marks: MarkTool;
  readonly lines: LineTool;
  readonly lens: LensTool;
  readonly modDisplay: ModDisplayTool;
  readonly modLight: ModLightTool;

  /** `faces`: the faces picked, across parts at Faces level. */
  constructor(private readonly ctx: WorkspaceContext, faces: () => readonly api.UvSelection[]) {
    this.marks = new MarkTool(ctx);
    this.lines = new LineTool(ctx);
    this.lens = new LensTool(ctx);
    const toolOpts = ctx.modRegistry ? { registry: ctx.modRegistry } : undefined;
    this.modDisplay = new ModDisplayTool(ctx, faces, toolOpts);
    this.modLight = new ModLightTool(ctx, faces, toolOpts);
    this.marks.faces = faces;
  }

  register(): (() => void)[] {
    const { ctx } = this;
    return [
      ctx.actions.register('surface.mark', { run: () => this.marks.open() }),
      ctx.actions.register('surface.lines', { run: () => this.lines.open() }),
      ctx.actions.register('surface.linesFromEdges', { run: () => void linesFromEdges(ctx) }),
      ctx.actions.register('surface.makeLens', { run: (at) => openLensMenu(ctx, at ?? ctx.view.pointer ?? [8, 8]) }),
    ];
  }
}

/** What the tab gets of it: its controls by the half they stand in, and what takes all of it out again. */
export interface MountedSheetTools {
  readonly parts: Partial<Record<SurfaceControl, HTMLElement[]>>;
  dispose(): void;
}

/** Puts the tools' buttons, the route list and the rows into the Surface tab. */
export function mountSheetTools(ctx: WorkspaceContext, places: SheetPlaces, { marks, lines, lens, modDisplay, modLight }: SheetTools): MountedSheetTools {
  const t = TEXT.surface.marks;
  const col = TEXT.surface.column;

  const offTools: (() => void)[] = [];
  const shelfButton = (name: 'image' | 'spline' | 'lens', toolId: string, label: string, tip: string, tool: MarkTool | LineTool | LensTool | ModLightTool, start: () => void): HTMLButtonElement => {
    const b = document.createElement('button');
    b.type = 'button';
    b.dataset.sheetTool = toolId;
    b.title = tip;
    b.setAttribute('aria-label', label);
    b.setAttribute('aria-pressed', 'false');
    b.append(icon(name));
    b.addEventListener('click', () => (tool.active ? tool.putDown() : start()));
    const show = (): void => {
      b.classList.toggle('on', tool.active);
      b.setAttribute('aria-pressed', String(tool.active));
    };
    show();
    offTools.push(tool.onChange(show));
    return b;
  };
  const buttons = [
    shelfButton('image', 'image', t.markTool, t.markTip, marks, () => marks.open()),
    shelfButton('spline', 'spline', t.lineTool, t.lineTip, lines, () => lines.open()),
    shelfButton('lens', 'lens', col.lens.button, col.lens.tip, lens, () => lens.open()),
    shelfButton('lens', 'modLight', 'Make Mod Light', 'Attach a dynamic #osm1-light- tag pre-filled from face paint.', modLight, () => modLight.open()),
  ];
  frameStrips()?.shelf.append(...buttons);
  /** Lens works on the picked parts, so it says when none of them can become one. While it is open its button puts it away. */
  const showLens = (): void => {
    const b = buttons[2]!, why = lens.active ? null : lens.why();
    b.disabled = why !== null;
    b.title = why ?? col.lens.tip;
    const ml = buttons[3]!, mlWhy = modLight.active ? null : modLight.why();
    ml.disabled = mlWhy !== null;
    ml.title = mlWhy ?? 'Attach a dynamic #osm1-light- tag pre-filled from face paint.';
  };
  offTools.push(lens.onChange(showLens), modLight.onChange(showLens));

  const modDisplayBtn = button('Make Mod Display', () => (modDisplay.active ? modDisplay.putDown() : modDisplay.open()), 'Apply a mod display or display pack to the selected part or face.');
  modDisplayBtn.dataset.sheetTool = 'modDisplay';
  modDisplayBtn.prepend(icon('square-square'));
  const showModDisplay = (): void => {
    modDisplayBtn.classList.toggle('on', modDisplay.active);
    modDisplayBtn.setAttribute('aria-pressed', String(modDisplay.active));
  };
  showModDisplay();
  offTools.push(modDisplay.onChange(showModDisplay));

  const route = document.createElement('div');
  route.className = 'sheet-routes';
  const rows = document.createElement('div');
  rows.className = 'sheet-marks';
  // Under the running tool's options, which stand on top of the column on every tab (frame/tool-slot.ts).
  const slot = ctx.slot.element;
  if (slot.parentElement === places.column) places.column.insertBefore(route, slot.nextElementSibling);
  else places.column.prepend(route);
  places.marks.append(modDisplayBtn, rows);

  const openGroup = (el: Element | null): void => {
    if (!el) return ctx.status(t.routes.unavailable);
    if (el.classList.contains('closed')) el.querySelector<HTMLElement>('.gh')?.click();
    el.scrollIntoView({ block: 'nearest' });
  };
  const open = (o: Opens): void => {
    places.turnTo(halfOf(o));
    if ('group' in o) return openGroup(places.column.querySelector(`[data-group="${o.group}"]`));
    if ('form' in o) return places.openForm(o.form);
    if ('pane' in o) return places.openPane();
    if ('tool' in o) return o.tool === 'lines' ? lines.open('lines') : marks.open(o.tool === 'decals' ? { shows: 'decal' } : {});
    if (!ctx.actions.run(o.action, ctx.view.mode)) ctx.status(t.routes.unavailable);
  };

  const showRoute = (): void => {
    const h = ctx.session.host;
    const now = chosen ?? routeOf(h.design, h.companion, ctx.selection.ids);
    const options: (readonly [string, string])[] = [['', t.routes.none], ['exterior', t.routes.names.exterior], ['interior', t.routes.names.interior]];
    const which = selectField('route', now ?? '', options, (v) => {
      chosen = v === 'exterior' || v === 'interior' ? v : null;
      showRoute();
    });
    const steps = (now ? ROUTES[now] : []).map((s, i) => ({ ...s, label: `${i + 1}. ${t.routes.steps[s.id]}` }));
    const line = ctx.jobs.surface.now === 'detailing';
    route.classList.toggle('line', line);
    if (!line) return route.replaceChildren(row(t.routes.title, which), ...steps.map((s) => button(s.label, () => open(s.opens))));
    // A step is a place to go to and nothing that is on: the select goes back, so that the same step can be chosen again.
    const step = selectField('route-step', '', [['', col.route.choose], ...steps.map((s) => [s.id, s.label] as const)], (v) => {
      step.value = '';
      const to = steps.find((s) => s.id === v);
      if (to) open(to.opens);
    });
    step.disabled = !steps.length;
    step.title = col.route.stepTip;
    step.setAttribute('aria-label', col.route.step);
    route.replaceChildren(row(t.routes.title, which), step);
  };
  /** The design and the pick the rows are of. */
  let of: { readonly host: unknown; readonly ids: readonly number[] } = { host: null, ids: [] };
  const showRows = (): void => {
    const h = ctx.session.host;
    const ids = [...ctx.selection.ids, ...ctx.selection.lines];
    const typed = typedIn(rows);
    if (typed && (of.host !== h || of.ids.join() !== ids.join())) {
      // The words are the last pick's: they go to it as a click elsewhere would send them, unless it is gone.
      if (of.host === h && of.ids.every((id) => rowOf(h.design, id))) typed.blur();
      typed.dataset.gone = 'yes';
      delete typed.dataset.typed;
    }
    of = { host: h, ids };
    const any = sheetParts(h.companion, ids);
    refilled(rows, () => {
      // With nothing to list, nothing: the shelf's buttons carry their own tips.
      return any.marks.length || any.lines.length ? [...markRows(ctx), ...lineRows(ctx)] : [];
    });
  };
  const refresh = (): void => {
    showRoute();
    showRows();
    showLens();
  };

  let host = ctx.session.host;
  let offHost = host.onChange(refresh);
  const offs = [
    ctx.selection.onChange(refresh),
    ctx.view.edit.onChange(refresh),
    ctx.jobs.surface.onChange(showRoute),
    ctx.session.onState(() => {
      if (ctx.session.host === host) return;
      offHost();
      host = ctx.session.host;
      offHost = host.onChange(refresh);
      closeLensMenu();
      refresh();
    }),
    () => offHost(),
    ...offTools,
  ];
  refresh();

  return {
    parts: { mark: [buttons[0]!], lines: [buttons[1]!], lens: [buttons[2]!, buttons[3]!], route: [route] },
    dispose: () => {
      for (const off of offs) off();
      for (const b of buttons) b.remove();
      modDisplayBtn.remove();
      route.remove();
      rows.remove();
    },
  };
}
