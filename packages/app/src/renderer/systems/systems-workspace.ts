// SPDX-License-Identifier: MIT
// The Systems tab: the shared view on the left and, on the right, one of two halves. Volumes and modules is where a ship is
// balanced: every slider with what it gives and its module (volume-sliders.ts, which Preview has too). Ship is what it is: its
// name, kind and streamlining, its crew, and its stations and turrets with their modules. The switch is the frame's
// (ctx.jobs.systems). The game's whole report opens beside the sliders, so it can stay open while one is dragged.
import './systems.css';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { SYSTEM_MARKER_KEYS, type SystemMarkerKey } from '../../shared/mods/protocol';
import type { SystemsView } from '../../shared/doc-protocol';
import { REPORT_WIDTHS } from '../../shared/layout';
import type { DocumentHost } from '../document';
import type { Workspace, WorkspaceContext } from '../workspaces';
import { splitter, viewFrame } from '../model/model-workspace';
import { rowLabel } from '../view/picking';
import { rowOf } from '../view/part-rows';
import { el, setText } from './dom';
import { CrewView } from './crew-view';
import { ModuleRow } from './module-row';
import { qualityField, type QualityField } from './quality-field';
import { readShipCrewOverride, setShipCrewOverrideEdits } from './ship-crew-override';
import { ShipPanel } from './ship-panel';
import { SYSTEM_MARKER_LABELS, SystemMarkerTool, formatMarkerCoords } from './system-marker-tool';
import { TurretView } from './turret-view';
import { drawReport, reportText } from './report-view';
import { systemMarkerEntries, volumeRows } from './volume-rows';
import { hullDetails, volumeSliders, type VolumeSliders } from './volume-sliders';

export { PREVIEW_DELAY_MS } from './volume-sliders';

/** How long Crew may take after the answer before the section shows the working mark. */
export const CREW_WORKING_MS = 250;

/** The report stays open or shut while the window is, whatever tab shows. */
let reportOpen = false;

/** How far this tab's column can be dragged, px. It starts from the window (systems.css) and is its own: the sliders need more than another tab's column has. */
export const SYSTEMS_COLUMN = { min: 360, max: 720 } as const;
/** The width it was dragged to, kept while the page lives. */
let columnWidth: number | null = null;

interface SystemMarkerRowEls {
  readonly root: HTMLElement;
  readonly label: HTMLElement;
  readonly status: HTMLElement;
  readonly pinBtn: HTMLButtonElement;
  readonly clearBtn: HTMLButtonElement;
}

class SystemsPanel {
  readonly element = el('div');
  private readonly aside = el('aside', 'sys');
  private readonly sliders: VolumeSliders;
  private readonly volumesHalf = el('div', 'half');
  private readonly shipHalf = el('div', 'half');
  private readonly minQuality: QualityField;
  private readonly shipFailed = el('p', 'failed');
  private readonly report = el('section', 'report sys');
  /** The report with the handle on its left edge, which its scrolling doesn't carry away. */
  private readonly reportFrame = el('div', 'report-frame');
  private readonly reportHead = el('h3', 'report-title');
  private readonly reportHull = el('div', 'report-hull');
  private readonly reportEl = el('div', 'report-lines');
  private readonly reportBtn = el('button', 'report-open', TEXT.systems.fullReport);
  /** While a turret or a transporter is picked: that its map or its pads stand in the half Ship, and the way there. */
  private readonly inShip = el('button', 'in-ship');
  /** The module of the selected station, console or turret, and what fits it (module-row.ts). */
  private readonly partRow: ModuleRow;
  /** The ship's name, kind and streamlining (ship-panel.ts). */
  private readonly shipPanel: ShipPanel;
  /** Who crews the ship (crew-view.ts). */
  private readonly crewView: CrewView;
  /** The selected turret's map of blocked shots (turret-view.ts). */
  private readonly turretView: TurretView;
  /** Interactive 3D pin placement/dragging controller for all 9 canonical system markers. */
  private readonly markerTool: SystemMarkerTool;
  private readonly markersSection = el('section', 'sys-markers');
  private readonly markerRows = new Map<SystemMarkerKey, SystemMarkerRowEls>();

  private host: DocumentHost;
  private offHost: () => void;
  private readonly offs: (() => void)[] = [];
  private disposed = false;
  private shipWanted = false;

  constructor(private readonly ctx: WorkspaceContext) {
    const t = TEXT.systems;
    this.element.id = 'systemsspace';
    this.aside.id = 'systems';
    this.host = ctx.session.host;
    this.sliders = volumeSliders({ host: () => ctx.session.host, status: ctx.status, toName: () => this.showShip() });
    this.minQuality = qualityField('minq-input', t.minQuality, t.minQualityTip, (q) => void this.sliders.setMinQuality(q), () => this.sliders.view?.minQuality ?? null);

    this.partRow = new ModuleRow({ host: () => ctx.session.host, status: ctx.status });
    this.turretView = new TurretView(ctx);
    const picked = el('div', 'picked-part');
    picked.append(this.partRow.element, this.turretView.element);
    this.crewView = new CrewView((id) => this.pickPart(id), picked);
    this.shipPanel = new ShipPanel({
      run: async (label, patch) => {
        this.sliders.preview(null);
        await this.sliders.run(label, () => [api.setDesignProperties(patch)]);
        this.sliders.refresh();
      },
      preview: (patch) => this.sliders.preview(patch && [api.setDesignProperties(patch)]),
      minQuality: [this.minQuality.element, el('p', 'quality-help', t.minQualityHelp)],
      setNpcCrew: async (count) => {
        let edits: api.Edit[];
        try {
          edits = setShipCrewOverrideEdits(this.host.design, count);
        } catch (err) {
          this.ctx.status(err instanceof Error ? err.message : String(err), 'problem');
          return;
        }
        if (edits.length === 0) return;
        const label = TEXT.shipPage.label.npcCrew(count === null ? TEXT.shipPage.npcCrewAuto : String(count));
        await this.sliders.run(label, () => edits);
        this.shipPanel.drawNpcCrew(readShipCrewOverride(this.host.design));
      },
    });
    this.shipFailed.hidden = true;

    const foot = el('div', 'foot');
    this.reportBtn.type = 'button';
    this.reportBtn.title = t.fullReportTip;
    this.reportBtn.addEventListener('click', () => this.showReport(!reportOpen));
    this.inShip.type = 'button';
    this.inShip.addEventListener('click', () => {
      ctx.jobs.systems.set('ship');
      this.crewView.reveal();
    });
    // At the foot it is in sight wherever the column is scrolled, and no row moves as it comes and goes.
    foot.append(this.reportBtn, this.inShip);

    const copy = el('button', 'copy', t.copyReport);
    copy.type = 'button';
    copy.addEventListener('click', () => void this.copyReport());
    const close = el('button', 'close', t.closeReport);
    close.type = 'button';
    close.addEventListener('click', () => {
      this.showReport(false);
      this.reportBtn.focus();
    });
    const head = el('div', 'report-head');
    head.append(this.reportHead, copy, close);
    this.report.append(head, this.reportHull, this.reportEl);

    this.volumesHalf.append(this.sliders.element, this.buildSystemMarkersSection());
    this.markerTool = new SystemMarkerTool({
      host: () => this.host,
      view: ctx.view,
      status: ctx.status,
      onChange: () => this.drawSystemMarkers(),
    });
    this.shipHalf.append(this.shipFailed, this.shipPanel.element, this.crewView.element);
    this.aside.append(this.volumesHalf, this.shipHalf, foot);
    // The report and the box of what changes lie over the view's edge, so nothing in the column moves as they come and go.
    // The report's left edge is dragged, and its width is kept for the next ship.
    const wide = (px: number): void => this.reportFrame.style.setProperty('--report-width', `${px}px`);
    wide(ctx.layout.now.reportWidth);
    this.reportFrame.append(
      this.report,
      splitter(this.reportFrame, {
        min: REPORT_WIDTHS[0],
        max: REPORT_WIDTHS[1],
        width: (px) => {
          wide(px);
          ctx.layout.change({ reportWidth: px });
        },
      }),
    );
    const beside = el('div', 'beside');
    beside.append(this.reportFrame, this.sliders.changes);
    const width = (px: number): void => {
      columnWidth = px;
      // The ship keeps the larger part of the window.
      this.element.style.setProperty('--right-width', `min(${px}px, 48vw)`);
    };
    if (columnWidth !== null) width(columnWidth);
    this.element.append(viewFrame(ctx, 'systems', this.aside), this.aside, beside, splitter(this.element, { ...SYSTEMS_COLUMN, width }));

    this.offHost = this.host.onChange(() => {
      this.turretView.changed();
      this.markerTool.refresh();
      this.shipPanel.drawNpcCrew(readShipCrewOverride(this.host.design));
    });
    this.offs.push(
      ctx.row.put({ start: ctx.jobs.systems.element }),
      ctx.jobs.systems.onChange(() => this.showHalf()),
      this.sliders.onFigures((v, was) => this.draw(v, was)),
      this.sliders.onFailed((why) => {
        this.shipFailed.hidden = false;
        setText(this.shipFailed, t.failed(why));
      }),
      ctx.selection.onChange(() => this.showPicked()),
      ctx.session.onState(() => {
        if (ctx.session.host === this.host) return;
        // Another design: nothing of the last one carries over.
        this.offHost();
        this.host = ctx.session.host;
        this.offHost = this.host.onChange(() => {
          this.turretView.changed();
          this.markerTool.refresh();
          this.shipPanel.drawNpcCrew(readShipCrewOverride(this.host.design));
        });
        this.markerTool.cancel();
        this.markerTool.refresh();
        this.clearCrewTimer();
        this.shipPanel.reset();
        // A turret of the design before has nothing to do with the one that has its id here.
        this.turretView.reset();
        this.reportEl.replaceChildren();
        this.sliders.hostChanged();
        this.showPicked();
      }),
    );
    this.showHalf();
    this.showReport(reportOpen);
    this.showPicked();
    this.drawSystemMarkers();
  }

  private buildSystemMarkersSection(): HTMLElement {
    const section = this.markersSection;
    section.style.marginTop = '8px';
    section.style.paddingTop = '4px';
    section.style.borderTop = '1px solid var(--line)';
    const heading = el('h3', 'sys-markers-head', 'System Markers');
    const help = el('p', 'detail', 'Pin custom 3D positions for mod events and effects, or leave on Auto.');
    const list = el('div', 'sys-markers-list');
    list.style.display = 'flex';
    list.style.flexDirection = 'column';
    list.style.gap = '2px';

    for (const key of SYSTEM_MARKER_KEYS) {
      const root = el('div', 'sys-marker-row');
      root.dataset.sysMarker = key;
      root.style.display = 'grid';
      root.style.gridTemplateColumns = 'minmax(0, 1fr) auto auto';
      root.style.gap = '2px 4px';
      root.style.alignItems = 'center';
      root.style.padding = '2px 0';
      root.style.borderTop = '1px solid var(--line)';

      const info = el('div', 'sys-marker-info');
      info.style.display = 'flex';
      info.style.flexDirection = 'column';
      info.style.minWidth = '0';

      const label = el('span', 'sys-marker-label', SYSTEM_MARKER_LABELS[key]);
      label.style.color = 'var(--text)';
      label.style.fontSize = '12px';

      const status = el('span', 'sys-marker-status', 'Auto');
      status.style.color = 'var(--text-dim)';
      status.style.fontSize = '11px';

      info.append(label, status);

      const pinBtn = el('button', 'sys-marker-pin', 'Pin Location');
      pinBtn.type = 'button';
      pinBtn.dataset.sysMarkerPin = key;
      pinBtn.style.fontSize = '11px';
      pinBtn.style.padding = '2px 6px';
      pinBtn.title = `Click in the 3D view to pin ${SYSTEM_MARKER_LABELS[key]} (#osm1-x-sys-${key})`;
      pinBtn.addEventListener('click', () => this.markerTool.togglePin(key));

      const clearBtn = el('button', 'sys-marker-clear', 'Clear');
      clearBtn.type = 'button';
      clearBtn.dataset.sysMarkerClear = key;
      clearBtn.hidden = true;
      clearBtn.style.fontSize = '11px';
      clearBtn.style.padding = '2px 6px';
      clearBtn.title = `Clear custom location for ${SYSTEM_MARKER_LABELS[key]} (return to Auto)`;
      clearBtn.addEventListener('click', () => void this.markerTool.clear(key));

      root.append(info, pinBtn, clearBtn);
      list.append(root);
      this.markerRows.set(key, { root, label, status, pinBtn, clearBtn });
    }

    section.append(heading, help, list);
    return section;
  }

  private drawSystemMarkers(): void {
    const markers = this.markerTool.markers();
    const active = this.markerTool.activeKey;
    const rows = this.sliders.view ? volumeRows(this.sliders.view) : [];
    const entries = new Map(systemMarkerEntries(rows).map((e) => [e.key, e]));

    for (const key of SYSTEM_MARKER_KEYS) {
      const els = this.markerRows.get(key);
      if (!els) continue;
      const point = markers[key] ?? null;
      const isSet = point !== null;
      const isArmed = active === key;
      const entry = entries.get(key);

      els.root.dataset.hasVolumeRow = entry?.hasVolumeRow ? '1' : '0';
      els.root.dataset.markerState = isSet ? 'custom' : 'auto';

      const statusText = isArmed
        ? 'Click in view…'
        : isSet
          ? formatMarkerCoords(point)
          : entry?.hasVolumeRow
            ? 'Auto'
            : 'Auto (no volume row)';
      setText(els.status, statusText);
      els.status.style.color = isArmed
        ? 'var(--accent-strong)'
        : isSet
          ? 'var(--text)'
          : 'var(--text-dim)';

      setText(els.pinBtn, isArmed ? 'Cancel Pin' : isSet ? 'Move Pin' : 'Pin Location');
      els.pinBtn.setAttribute('aria-pressed', String(isArmed));
      els.pinBtn.style.background = isArmed ? 'var(--bg-pressed)' : '';
      els.pinBtn.style.borderColor = isArmed ? 'var(--accent)' : '';
      els.pinBtn.style.color = isArmed ? 'var(--text-strong)' : '';

      els.clearBtn.hidden = !isSet;
      els.clearBtn.disabled = !isSet;
    }
  }

  /** A row of the stations was clicked: its part is selected and framed in the view. */
  private pickPart(id: number): void {
    this.ctx.selection.set([id]);
    this.ctx.actions.run('view.frameSelected', this.ctx.view.mode);
  }

  private showPicked(): void {
    const ids = this.ctx.selection.ids;
    this.partRow.show(ids);
    this.turretView.show(ids);
    this.crewView.show(ids.length === 1 ? ids[0]! : null);
    this.sliders.mark(ids);
    this.showInShip();
  }

  private showInShip(): void {
    const ids = this.ctx.selection.ids;
    const type = ids.length === 1 ? rowOf(this.host.design, ids[0]!)?.type : undefined;
    const T = api.PART_TYPES;
    const text = type === T.Turret ? TEXT.systems.turretInShip : type === T.StationTransporter || type === T.ConsoleTransporter ? TEXT.systems.padsInShip : null;
    this.inShip.hidden = text === null || this.ctx.jobs.systems.now === 'ship';
    if (text !== null) setText(this.inShip, text);
  }

  private showHalf(): void {
    const ship = this.ctx.jobs.systems.now === 'ship';
    this.volumesHalf.hidden = ship;
    this.shipHalf.hidden = !ship;
    this.showInShip();
    this.sliders.preview(null);
  }

  /** The Ship half, with the keys in the name once it shows a ship. */
  showShip(): void {
    this.ctx.jobs.systems.set('ship');
    if (this.sliders.view) this.shipPanel.focus();
    else this.shipWanted = true;
  }

  private showReport(open: boolean): void {
    reportOpen = open;
    this.sliders.reportShows(open);
    this.report.hidden = this.reportFrame.hidden = !open;
    this.reportBtn.setAttribute('aria-expanded', String(open));
    const v = this.sliders.view;
    if (open && v) drawReport(this.reportEl, v.report);
  }

  dispose(): void {
    this.disposed = true;
    this.clearCrewTimer();
    this.offHost();
    for (const off of this.offs) off();
    this.markerTool.dispose();
    this.sliders.dispose();
    this.partRow.dispose();
    this.turretView.dispose();
    this.element.remove();
  }

  key(e: KeyboardEvent): boolean {
    if (this.markerTool.key(e)) return true;
    return this.sliders.key(e);
  }
  busy(): boolean {
    return this.markerTool.busy() || this.sliders.busy();
  }
  beforeUndo(): Promise<void> {
    return this.sliders.beforeUndo();
  }

  private async copyReport(): Promise<void> {
    const v = this.sliders.view;
    if (!v) return;
    try {
      await navigator.clipboard.writeText(reportText(v.report));
      this.ctx.status(TEXT.systems.reportCopied);
    } catch (err) {
      this.ctx.status(err instanceof Error ? err.message : String(err), 'problem');
    }
  }

  // ------------------------------------------------------------------ drawing

  private draw(v: SystemsView, was: SystemsView | null): void {
    if (this.disposed) return;
    this.shipFailed.hidden = true;
    this.minQuality.show(v.minQuality);
    this.shipPanel.draw(v.ship, readShipCrewOverride(this.host.design));
    setText(this.reportHead, TEXT.systems.report(String(this.sliders.quality())));
    this.reportHull.replaceChildren(...hullDetails(v).map((l) => el('p', 'detail', l)));
    // Drawn only while it is open: a drag has one answer after another.
    if (reportOpen) drawReport(this.reportEl, v.report, was?.report ?? null);
    this.drawCrew(v);
    this.askCrew(v);
    this.drawSystemMarkers();
    if (this.shipWanted) {
      this.shipWanted = false;
      this.shipPanel.focus();
    }
  }

  /**
   * The Crew section of `v`: its rows, or, while the checks it reads run, what the section showed before. The working mark
   * comes only when Crew has taken longer than CREW_WORKING_MS after the answer (askCrew), so a small ship, whose Crew
   * follows in milliseconds, never flashes it.
   */
  private drawCrew(v: SystemsView): void {
    if (v.crew) {
      this.clearCrewTimer();
      this.crewMarked = false;
      this.crewView.draw(v.crew, (id) => {
        const p = rowOf(this.host.design, id);
        return p ? rowLabel(p, this.host.companion) : null;
      });
    } else if (this.crewMarked) this.crewView.note('working', TEXT.systems.crew.working);
  }

  /** The working mark is on show (it stays until Crew or its failure replaces it). */
  private crewMarked = false;
  private crewTimer: ReturnType<typeof setTimeout> | null = null;
  private clearCrewTimer(): void {
    if (this.crewTimer !== null) clearTimeout(this.crewTimer);
    this.crewTimer = null;
  }

  /** The newest view's Crew section is asked for apart, since its checks take long on a large ship; an answer for an older view is dropped. */
  private crewAsked = 0;
  private askCrew(v: SystemsView): void {
    if (v.crew) return;
    const asked = ++this.crewAsked;
    const host = this.host;
    const late = (): boolean => this.disposed || host !== this.host || asked !== this.crewAsked || this.sliders.view !== v;
    this.clearCrewTimer();
    this.crewTimer = setTimeout(() => {
      this.crewTimer = null;
      if (late() || v.crew) return;
      this.crewMarked = true;
      this.drawCrew(v);
    }, CREW_WORKING_MS);
    host.systemsCrew(this.sliders.quality()).then(
      (c) => {
        if (late()) return;
        if (c.ok) {
          v.crew = c.crew;
          this.drawCrew(v);
        } else if ('refused' in c) this.crewFailed(c.refused);
        // Stale: the design moved on; its own answer asks again.
      },
      (err: unknown) => {
        if (!late()) this.crewFailed(err instanceof Error ? err.message : String(err));
      },
    );
  }

  private crewFailed(why: string): void {
    this.clearCrewTimer();
    this.crewMarked = false;
    this.crewView.note('failed', TEXT.systems.crew.failed(why));
  }
}

let panel: SystemsPanel | null = null;

/** File › Ship Properties, once the Systems tab is shown. */
export function showShipProperties(): void {
  panel?.showShip();
}

export const systemsWorkspace: Workspace = {
  id: 'systems',
  title: TEXT.systems.tab,
  mount(el, ctx) {
    panel = new SystemsPanel(ctx);
    el.append(panel.element);
  },
  unmount() {
    panel?.dispose();
    panel = null;
  },
  key: (e) => panel?.key(e) ?? false,
  busy: () => panel?.busy() ?? false,
  beforeUndo: () => panel?.beforeUndo() ?? Promise.resolve(),
};
