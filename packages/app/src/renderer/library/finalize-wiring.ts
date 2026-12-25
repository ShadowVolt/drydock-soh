// SPDX-License-Identifier: MIT
// What joins Finalize and the Library panel to the page (Systems S1 Task 8): both live as long as it does and stand in the
// Launch column (launch/launch-workspace.ts). Here too: File › Finalize… and Save to Library… from any tab, which open that tab,
// the way from a refusal to its cause, Show on a hidden box, the hook's state for the
// status bar while the panel or the save is open, and Claude's finalize and library calls, which run through the page
// so the user's own questions and buttons show there.
import * as api from '@drydock-soh/core/api';
import type { ClaudeFileCommand, DrydockBridge } from '../../shared/ipc';
import { TEXT } from '../../shared/text';
import type { Binding } from '../../shared/keys';
import { jumpTarget } from '../checks/problem-list';
import type { DocumentSession } from '../document';
import type { Selection } from '../view/picking';
import type { ViewPane } from '../view/view-pane';
import type { StatusFn } from '../status-message';
import { mountFinalize, type FinalizeOutcome, type FinalizePart } from '../launch/finalize';
import { setLaunchParts, showCause, showProblems } from '../launch/launch-workspace';
import { el } from '../systems/dom';
import { mountLibraryPanel, type LibraryPanel } from './library-panel';

const FEET_PER_METER = 3.28083989501312;

export interface FinalizeWiringDeps {
  bridge: DrydockBridge;
  session: DocumentSession;
  selection: Selection;
  view: ViewPane;
  status: StatusFn;
  keymap(): readonly Binding[];
  /** The elements of index.html: Finalize's place, the panel's `<details>` and the status bar's game segment. */
  dialogEl: HTMLElement;
  panelEl: HTMLElement;
  gameEl: HTMLElement;
  /** Goes to the Launch tab. */
  toLaunch(): void;
}

export interface FinalizeWiring {
  dialog: FinalizePart;
  panel: LibraryPanel;
  /** File › Finalize…: Launch, with Finalize started, or where it stands when it is open already. */
  finalize(): void;
  /** File › Save to Library…: the same at its library step, with Finalize first when the design changed. */
  saveToLibrary(): Promise<void>;
  /** Claude's finalize_design and library tools, as page commands: whether it did it, and what to tell Claude. */
  claude(cmd: Extract<ClaudeFileCommand, { kind: 'finalize' | 'library-save' | 'library-open' | 'library-media' }>): Promise<{ ok: boolean; text: string }>;
}

export function wireFinalize(d: FinalizeWiringDeps): FinalizeWiring {
  // The hook's state in the status bar: the newest text any open part gave, and nothing once none is open.
  const game = new Map<string, string>();
  const setGame = (key: string, text: string | null): void => {
    if (text === null) game.delete(key);
    else {
      game.delete(key);
      game.set(key, text);
    }
    const last = [...game.values()].at(-1) ?? '';
    d.gameEl.textContent = last;
    d.gameEl.hidden = last === '';
  };

  /** A refusal the list of problems doesn't have: its parts are selected, its points marked and the view framed, as a place of the list is. */
  const jump = (p: api.Problem): void => {
    const { view, selection } = d;
    if (view.busy()) return;
    const design = d.session.host.design;
    const local = view.shown.local.ids;
    const flag = (id: number, test: (x: api.Part) => boolean): boolean => {
      const part = api.getPart(design, id);
      return part !== null && test(part);
    };
    const t = jumpTarget(
      p,
      (id) => api.getPart(design, id) !== null,
      (id) => view.scene.object(id) !== null,
      (ids) => view.scene.boxOf(ids),
      { hidden: (id) => flag(id, api.isHidden), locked: (id) => flag(id, api.isLocked), outside: (id) => local !== null && !local.has(id), keymap: d.keymap() },
    );
    selection.set(t.select);
    view.showMarkers(t.points);
    if (t.frame) view.frameOn(t.frame);
    d.status(t.said ?? '');
  };

  /** Show on a hidden box: the view frames it, marking its corners. A preview; nothing is added to the design. */
  const showBox = (from: readonly number[], to: readonly number[]): void => {
    const lo = from.map((v) => v * FEET_PER_METER) as unknown as api.Vec3;
    const hi = to.map((v) => v * FEET_PER_METER) as unknown as api.Vec3;
    const corners: api.Vec3[] = [];
    for (const x of [lo[0], hi[0]]) for (const y of [lo[1], hi[1]]) for (const z of [lo[2], hi[2]]) corners.push([x, y, z]);
    d.view.showMarkers(corners);
    d.view.frameOn({ min: lo, max: hi });
  };

  const dialog = mountFinalize({
    parent: d.dialogEl,
    session: d.session,
    bridge: d.bridge,
    status: d.status,
    tellView: () => d.view.tellView(),
    showCause: (key, first) => {
      if (!showCause(key)) jump(first);
    },
    showBox,
    openChecks: showProblems,
    openChanged: (open) => void (idle.hidden = open),
    gameStatus: setGame,
  });

  // Finalize's place in the column: its two buttons, and in their stead Finalize itself once one was pressed.
  const place = el('section');
  place.id = 'finalize-part';
  const idle = el('div', 'idle');
  const button = (cls: string, text: string, tip: string, act: () => void): HTMLButtonElement => {
    const b = el('button', cls, text);
    b.type = 'button';
    b.title = tip;
    b.addEventListener('click', act);
    return b;
  };
  idle.append(
    el('h2', '', TEXT.launch.finalize),
    button('finalize-open', TEXT.menu.finalize, TEXT.systems.finalizeTip, () => finalize()),
    button('library-open', TEXT.menu.saveToLibrary, TEXT.launch.saveTip, () => void saveToLibrary()),
  );
  place.append(idle, d.dialogEl);
  setLaunchParts({ finalize: place, library: d.panelEl });

  const inSight = (e: HTMLElement): void => {
    d.toLaunch();
    e.scrollIntoView({ block: 'nearest' });
  };
  const said = (r: FinalizeOutcome): void => {
    if (r.kind === 'refused') d.status(r.text, 'problem');
  };
  const finalize = (): void => {
    if (!dialog.isOpen) void dialog.openFinalize().then(said);
    inSight(place);
  };
  let asking = false;
  const saveToLibrary = async (): Promise<void> => {
    inSight(place);
    if (dialog.isOpen || asking) return;
    asking = true;
    try {
      // Before Finalize runs for it, not after.
      const r = await d.bridge.libraryFolder();
      if (!r.ready) return d.status(r.text ?? TEXT.launch.noFolder, r.text === null ? 'plain' : 'problem');
      if (r.text !== null) d.status(r.text, 'warning');
    } finally {
      asking = false;
    }
    if (!dialog.isOpen) void dialog.openFinalize({ thenLibrary: true }).then(said);
  };
  /** Claude started something the user has to see. In the middle of a move the tab stays, and the status bar says where it is. */
  const forClaude = (e: HTMLElement): void => {
    if (d.view.busy()) d.status(TEXT.launch.claudeThere);
    else inSight(e);
  };
  const panel = mountLibraryPanel(d.panelEl, {
    bridge: d.bridge,
    status: d.status,
    gameStatus: setGame,
    saveToLibrary: () => void saveToLibrary(),
    openPreferences: () => d.bridge.openPreferences(),
  });
  // A tab closing takes its page with it: a library request the game hasn't taken is withdrawn.
  window.addEventListener('pagehide', () => dialog.dispose());

  return {
    dialog,
    panel,
    finalize,
    saveToLibrary,
    async claude(cmd) {
      forClaude(cmd.kind === 'finalize' || cmd.kind === 'library-save' ? place : d.panelEl);
      if (cmd.kind === 'finalize') {
        const r = await dialog.openFinalize({ accept: cmd.accept ?? [], byClaude: true });
        if (r.kind === 'written') return { ok: true, text: [TEXT.finalize.claudeWrote(r.path), ...(r.lines ?? [])].join('\n') };
        return { ok: false, text: r.kind === 'closed' ? TEXT.finalize.claudeClosed : TEXT.finalize.claudeRefused(r.text) };
      }
      if (cmd.kind === 'library-save') {
        const r = await dialog.saveToLibrary(cmd.mode ? { mode: cmd.mode } : {});
        if (r.kind === 'closed') return { ok: false, text: r.text };
        return { ok: r.outcome.kind === 'done', text: [r.outcome.text, ...r.outcome.lines].join('\n') };
      }
      const o = await panel.ask(cmd.kind === 'library-open' ? 'open' : 'media');
      if (o === null) return { ok: false, text: TEXT.library.dismissed };
      return { ok: o.kind === 'done', text: [o.text, ...o.lines].join('\n') };
    },
  };
}
