// SPDX-License-Identifier: MIT
// The Launch tab, last in the row: one right column beside the shared view, top to bottom: what is wrong with the ship
// (checks/problems-panel.ts), Finalize with Save to Library, and the Game library. Finalize and the library live as long as the page
// (library/finalize-wiring.ts), so a pass, what was ticked and a wait for the game go on while another tab shows.
import { pageProblems } from '../checks/problems';
import { ProblemsPanel } from '../checks/problems-panel';
import { viewFrame } from '../model/model-workspace';
import { ModFeatureRegistry } from '../mods/feature-registry';
import { el } from '../systems/dom';
import { TEXT } from '../../shared/text';
import type { Workspace } from '../workspaces';
import { ModPacksPanel } from './mod-packs-panel';

export interface LaunchParts {
  /** Finalize and Save to Library. */
  readonly finalize: HTMLElement;
  /** The Game library, which stands with the project's files on the other tabs and goes back there. */
  readonly library: HTMLElement & { open?: boolean };
}

let parts: (LaunchParts & { readonly home: HTMLElement | null }) | null = null;
let shown: {
  readonly root: HTMLElement;
  readonly column: HTMLElement;
  readonly problems: ProblemsPanel;
  readonly modPacks: ModPacksPanel;
} | null = null;

/** Whether the Game library stands open here, and with the project's files. Here it does from the start: open, it says what it needs. */
let openHere = true;
let openAtHome = false;

function place(): void {
  if (!shown || !parts) return;
  shown.column.append(parts.finalize, parts.library, shown.modPacks.element);
  openAtHome = parts.library.open === true;
  // Open already, by the user or for a question of Claude's, stays open.
  if (openHere) parts.library.open = true;
}

/** app.ts's one call, by way of wireFinalize: what the column shows under the problems. */
export function setLaunchParts(p: LaunchParts): void {
  parts = { ...p, home: p.library.parentElement };
  place();
}

/** Opens the cause with this key in the list; false when Launch isn't showing or the list doesn't have it. */
export function showCause(key: string): boolean {
  const list = pageProblems().list;
  if (!shown || !list || ![...list.groups.flatMap((g) => g.rows), ...list.details].some((r) => r.key === key)) return false;
  shown.problems.showCause(key);
  return true;
}

/** Brings the top of the column into sight: the list of problems. */
export function showProblems(): void {
  shown?.problems.element.scrollIntoView({ block: 'start' });
}

function leave(): void {
  if (!shown) return;
  shown.problems.dispose();
  shown.modPacks.dispose();
  if (parts) {
    parts.finalize.remove();
    openHere = parts.library.open === true;
    // A question of Claude's or a request that runs in it stays in sight.
    if (!parts.library.querySelector('.claude-ask:not([hidden]), .library-working:not([hidden])')) parts.library.open = openAtHome;
    parts.home?.append(parts.library);
  }
  shown.root.remove();
  shown = null;
}

export const launchWorkspace: Workspace = {
  id: 'launch',
  title: TEXT.frame.launchTab,
  mount(host, ctx) {
    leave();
    const root = el('div');
    root.id = 'launchspace';
    const column = el('aside');
    column.id = 'launch';
    const problemsModel = pageProblems();
    const registry = ctx.modRegistry ?? new ModFeatureRegistry();
    problemsModel.setModRegistry?.(registry);
    const problems = new ProblemsPanel(ctx, problemsModel);
    const modPacks = new ModPacksPanel(ctx, { registry });
    column.append(problems.element);
    // The view with its row and shelf, as on every tab, so it keeps its place and size.
    root.append(viewFrame(ctx, 'launch', column), column);
    shown = { root, column, problems, modPacks };
    place();
    if (!parts) {
      column.append(modPacks.element);
    }
    if (!ctx.modRegistry) {
      void registry.refresh().catch(() => undefined);
    }
    host.append(root);
  },
  unmount: leave, // the view stays alive, and so do its markers
};
