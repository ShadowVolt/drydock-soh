// SPDX-License-Identifier: MIT
// Launch workspace "Ship Mods & Bundled Packs" panel (DRMODPK\x1a bundler):
// - Lists every mod & asset pack referenced by parts on the ship (or already bundled / in companion.modPacks)
//   with status badge (`Installed & Signed`, `Installed (Unsigned)`, `Missing`, `Bundled (not installed)`).
// - Checkboxes for bundling into `.SoH` (`DRMODPK\x1a`) are enabled ONLY for installed signed asset packs
//   (`voice`, `klaxon`, `models`, `displays`) AND untouched already-bundled entries (so users can preserve
//   or explicitly uncheck an uninstalled bundled pack without losing it on save).
// - Live `X.X / 25.0 MB` budget meter; disables adding another pack when it would exceed 25 MB.
// - Calls `window.drydockMods?.bundledPacksSet?.(...)` and keeps `companion.modPacks` synced when supported.
import * as api from '@drydock-soh/core/api';
import type { ModCatalogEntryView, TabBundledPackView } from '../../preload/mods-bridge';
import type { ModFeatureCatalog, ModPackType } from '../../shared/mods/protocol';
import { el } from '../systems/dom';
import { partRows } from '../view/part-rows';
import type { WorkspaceContext } from '../workspaces';
import { EMPTY_MOD_FEATURE_CATALOG, matchCustomModId, ModFeatureRegistry } from '../mods/feature-registry';
import { parseGroupTags } from '../mods/tag-codec';

/** Maximum trailing `DRMODPK\x1a` chunk size per `.SoH` file (25 MiB). */
export const MAX_BUNDLED_PACK_BYTES = 25 * 1024 * 1024;

const STYLE_ATTR = 'data-drydock-mod-packs';

export type ShipPackStatus =
  | 'installed-signed'
  | 'installed-unsigned'
  | 'missing'
  | 'bundled-not-installed';

export interface ReferencedShipPack {
  readonly id: string;
  readonly packType: ModPackType | 'mod';
  readonly sourceTags: readonly string[];
  readonly partIds: readonly number[];
}

export interface InstalledAssetPackInfo {
  readonly id: string;
  readonly name: string;
  readonly version: string;
  readonly packType: ModPackType;
  readonly signed: boolean;
  readonly sizeBytes: number;
  readonly sha256?: string;
}

export interface ModPackRowModel {
  readonly id: string;
  readonly name: string;
  readonly version: string | null;
  readonly packType: ModPackType | 'mod';
  readonly status: ShipPackStatus;
  readonly statusLabel: string;
  readonly checked: boolean;
  readonly bundleable: boolean;
  readonly disabled: boolean;
  readonly disabledReason: string | null;
  readonly sizeBytes: number;
  readonly sha256: string | null;
  readonly partCount: number;
  readonly wouldExceedCap: boolean;
}

export interface ModPackBudgetModel {
  readonly totalBytes: number;
  readonly maxBytes: number;
  readonly usedMbText: string;
  readonly maxMbText: string;
  readonly pct: number;
  readonly overBudget: boolean;
}

export interface ModPacksPanelModel {
  readonly rows: readonly ModPackRowModel[];
  readonly budget: ModPackBudgetModel;
  readonly bundledIds: readonly string[];
}

export interface BuildModPackModelInput {
  readonly referenced: readonly ReferencedShipPack[];
  readonly catalog: ModFeatureCatalog;
  readonly bundled: readonly TabBundledPackView[];
  readonly installedAssets?: ReadonlyMap<string, InstalledAssetPackInfo>;
  readonly totalBytesOverride?: number;
  readonly maxBytes?: number;
}

export interface CompanionModPackRef {
  readonly id: string;
  readonly version: string;
  readonly sha256: string;
  readonly url?: string;
}

/** Formats bytes as megabytes with one decimal place (`"0.0"`, `"25.0"`). */
export function formatMb(bytes: number): string {
  const safe = Number.isFinite(bytes) && bytes > 0 ? bytes : 0;
  return (safe / (1024 * 1024)).toFixed(1);
}

function statusLabelOf(status: ShipPackStatus): string {
  switch (status) {
    case 'installed-signed':
      return 'Installed & Signed';
    case 'installed-unsigned':
      return 'Installed (Unsigned)';
    case 'bundled-not-installed':
      return 'Bundled (not installed)';
    case 'missing':
      return 'Missing';
  }
}

/** Scans every part on `design` and `companion.modPacks` for referenced mods and asset packs. */
export function collectShipReferencedPacks(
  design: api.Design,
  companion: api.Companion,
  registry: ModFeatureRegistry,
  listPartsFn?: (d: api.Design) => readonly { readonly id: number; readonly group: string }[],
  extraKnownModIds: Iterable<string> = [],
): ReferencedShipPack[] {
  const listParts = listPartsFn ?? partRows;
  const map = new Map<string, { id: string; packType: ModPackType | 'mod'; tags: Set<string>; parts: Set<number> }>();
  const ensure = (id: string, packType: ModPackType | 'mod', tag: string, partId: number | null): void => {
    let entry = map.get(id);
    if (!entry) {
      entry = { id, packType, tags: new Set(), parts: new Set() };
      map.set(id, entry);
    } else if (entry.packType === 'mod' && packType !== 'mod') {
      entry.packType = packType;
    }
    if (tag) entry.tags.add(tag);
    if (partId !== null) entry.parts.add(partId);
  };

  const catalog = registry.getCatalog();
  const displayKinds = registry.getDisplayKinds();
  const knownPackTypes = new Map<string, ModPackType>();
  for (const p of catalog.displayPacks) knownPackTypes.set(p.id, 'displays');
  for (const p of catalog.modelPacks) knownPackTypes.set(p.id, 'models');
  for (const p of catalog.voicePacks) knownPackTypes.set(p.id, 'voice');
  for (const p of catalog.klaxonPacks) knownPackTypes.set(p.id, 'klaxon');
  for (const p of catalog.npcPacks ?? []) knownPackTypes.set(p.id, 'npc');
  const allKnownModIds = new Set<string>([
    ...catalog.mods.map((m) => m.id),
    ...knownPackTypes.keys(),
    ...registry.getInstalledModIds(),
    ...(companion.modPacks ?? []).map((r) => r.id),
    ...extraKnownModIds,
  ]);

  let rows: readonly { readonly id: number; readonly group: string }[];
  try {
    rows = listParts(design);
  } catch {
    rows = [];
  }

  for (const part of rows) {
    if (!part.group) continue;
    const parsed = parseGroupTags(part.group, registry);

    if (parsed.model) {
      ensure(parsed.model.pack, 'models', parsed.model.raw, part.id);
    }
    if (parsed.display) {
      if (parsed.display.pack) {
        ensure(parsed.display.pack, 'displays', parsed.display.raw, part.id);
      } else {
        const match = displayKinds.find((d) => d.packId === null && d.kind === parsed.display!.kind);
        if (match) ensure(match.modId, 'mod', parsed.display.raw, part.id);
      }
    }
    if ((parsed.anim || parsed.light) && catalog.mods.some((m) => m.id === 'part-fx')) {
      ensure('part-fx', 'mod', parsed.anim?.raw ?? parsed.light?.raw ?? '', part.id);
    }
    for (const custom of parsed.custom) {
      ensure(custom.modId, knownPackTypes.get(custom.modId) ?? 'mod', custom.raw, part.id);
      // Include any `pack-ref` parameter values (e.g. voice/klaxon packs referenced by custom behaviors).
      const beh = registry.getBehaviors().find((b) => b.modId === custom.modId && b.id === custom.behaviorId);
      if (beh) {
        for (const p of beh.params) {
          if (p.type !== 'pack-ref') continue;
          const refId = custom.values[p.id];
          if (typeof refId === 'string' && refId.length > 0) {
            ensure(refId, p.pack_type, custom.raw, part.id);
          }
        }
      }
    }
    for (const unk of parsed.unknownTags) {
      const customId = matchCustomModId(unk, allKnownModIds);
      if (customId) {
        ensure(customId, knownPackTypes.get(customId) ?? 'mod', unk, part.id);
        continue;
      }
      const mdl = /^#osm1-model-([a-z][a-z0-9]{1,39})-([a-z][a-z0-9_]{0,31})/.exec(unk);
      if (mdl) ensure(mdl[1]!, 'models', unk, part.id);
    }
  }

  for (const ref of companion.modPacks ?? []) {
    ensure(ref.id, knownPackTypes.get(ref.id) ?? 'mod', '', null);
  }

  return [...map.values()].map((e) => ({
    id: e.id,
    packType: e.packType,
    sourceTags: [...e.tags],
    partIds: [...e.parts],
  }));
}

function buildInstalledAssetMap(
  catalog: ModFeatureCatalog,
  extra?: ReadonlyMap<string, InstalledAssetPackInfo>,
): Map<string, InstalledAssetPackInfo> {
  const sizeOf = (p: object): number => {
    const n = (p as { readonly sizeBytes?: number }).sizeBytes;
    return typeof n === 'number' && Number.isFinite(n) && n > 0 ? n : 0;
  };
  const map = new Map<string, InstalledAssetPackInfo>();
  for (const p of catalog.voicePacks) {
    map.set(p.id, { id: p.id, name: p.name, version: p.version, packType: 'voice', signed: p.signed, sizeBytes: sizeOf(p) });
  }
  for (const p of catalog.klaxonPacks) {
    map.set(p.id, { id: p.id, name: p.name, version: p.version, packType: 'klaxon', signed: p.signed, sizeBytes: sizeOf(p) });
  }
  for (const p of catalog.modelPacks) {
    map.set(p.id, { id: p.id, name: p.name, version: p.version, packType: 'models', signed: p.signed, sizeBytes: sizeOf(p) });
  }
  for (const p of catalog.displayPacks) {
    map.set(p.id, { id: p.id, name: p.name, version: p.version, packType: 'displays', signed: p.signed, sizeBytes: sizeOf(p) });
  }
  for (const p of catalog.npcPacks ?? []) {
    map.set(p.id, { id: p.id, name: p.name, version: p.version, packType: 'npc', signed: p.signed, sizeBytes: sizeOf(p) });
  }
  if (extra) {
    for (const [id, info] of extra) {
      map.set(id, info);
    }
  }
  return map;
}

/**
 * Pure state builder for `Ship Mods & Bundled Packs`.
 * Enforces signed-only bundling for installed asset packs, 25 MB budget capping,
 * and preserves untouched already-bundled entries even when not installed locally.
 */
export function buildModPackPanelModel(input: BuildModPackModelInput): ModPacksPanelModel {
  const maxBytes = input.maxBytes ?? MAX_BUNDLED_PACK_BYTES;
  const installedAssets = buildInstalledAssetMap(input.catalog, input.installedAssets);
  const installedMods = new Map(input.catalog.mods.map((m) => [m.id, m] as const));
  const bundledById = new Map(input.bundled.map((b) => [b.id, b] as const));
  const refById = new Map(input.referenced.map((r) => [r.id, r] as const));

  const computedTotal = input.bundled.reduce((sum, b) => sum + b.sizeBytes, 0);
  const totalBytes = input.totalBytesOverride ?? computedTotal;
  const pct = maxBytes > 0 ? Math.min(100, (totalBytes / maxBytes) * 100) : 0;

  const ids: string[] = [];
  const seen = new Set<string>();
  for (const r of input.referenced) {
    if (!seen.has(r.id)) {
      seen.add(r.id);
      ids.push(r.id);
    }
  }
  // Ensure any already-bundled entry (including uninstalled ones!) is always shown.
  for (const b of input.bundled) {
    if (!seen.has(b.id)) {
      seen.add(b.id);
      ids.push(b.id);
    }
  }

  const rows: ModPackRowModel[] = ids.map((id) => {
    const ref = refById.get(id);
    const bundled = bundledById.get(id);
    const asset = installedAssets.get(id);
    const mod = installedMods.get(id);
    const isChecked = bundled !== undefined;

    if (asset) {
      const status: ShipPackStatus = asset.signed ? 'installed-signed' : 'installed-unsigned';
      const sizeBytes = bundled?.sizeBytes ?? asset.sizeBytes;
      const canBundle = asset.signed;
      const wouldExceedCap = !isChecked && canBundle && sizeBytes > 0 && totalBytes + sizeBytes > maxBytes;
      let disabledReason: string | null = null;
      if (!asset.signed) {
        disabledReason = 'Unsigned packs cannot be bundled into .SoH files.';
      } else if (wouldExceedCap) {
        disabledReason = `Adding this pack (${formatMb(sizeBytes)} MB) would exceed the ${formatMb(maxBytes)} MB limit.`;
      }
      return {
        id,
        name: asset.name,
        version: bundled?.version ?? asset.version,
        packType: asset.packType,
        status,
        statusLabel: statusLabelOf(status),
        checked: isChecked,
        bundleable: canBundle,
        disabled: isChecked ? false : !canBundle || wouldExceedCap,
        disabledReason,
        sizeBytes,
        sha256: bundled?.sha256 ?? asset.sha256 ?? null,
        partCount: ref?.partIds.length ?? 0,
        wouldExceedCap,
      };
    }

    if (mod) {
      const status: ShipPackStatus = mod.signed ? 'installed-signed' : 'installed-unsigned';
      return {
        id,
        name: mod.name,
        version: mod.version,
        packType: 'mod',
        status,
        statusLabel: statusLabelOf(status),
        checked: isChecked,
        bundleable: isChecked,
        disabled: !isChecked,
        disabledReason: isChecked ? null : 'Code mods cannot be bundled into .SoH files; only signed asset packs can.',
        sizeBytes: bundled?.sizeBytes ?? 0,
        sha256: bundled?.sha256 ?? null,
        partCount: ref?.partIds.length ?? 0,
        wouldExceedCap: false,
      };
    }

    if (bundled) {
      // Review Focus #4: untouched already-bundled pack NOT installed locally.
      // Start checked & enabled so the user can preserve it byte-for-byte OR explicitly uncheck it.
      return {
        id,
        name: id,
        version: bundled.version,
        packType: ref?.packType ?? 'mod',
        status: 'bundled-not-installed',
        statusLabel: statusLabelOf('bundled-not-installed'),
        checked: true,
        bundleable: true,
        disabled: false,
        disabledReason: null,
        sizeBytes: bundled.sizeBytes,
        sha256: bundled.sha256,
        partCount: ref?.partIds.length ?? 0,
        wouldExceedCap: false,
      };
    }

    return {
      id,
      name: id,
      version: null,
      packType: ref?.packType ?? 'mod',
      status: 'missing',
      statusLabel: statusLabelOf('missing'),
      checked: false,
      bundleable: false,
      disabled: true,
      disabledReason: 'Not installed locally.',
      sizeBytes: 0,
      sha256: null,
      partCount: ref?.partIds.length ?? 0,
      wouldExceedCap: false,
    };
  });

  return {
    rows,
    budget: {
      totalBytes,
      maxBytes,
      usedMbText: formatMb(totalBytes),
      maxMbText: formatMb(maxBytes),
      pct,
      overBudget: totalBytes > maxBytes,
    },
    bundledIds: input.bundled.map((b) => b.id),
  };
}

/**
 * Computes the next bundled pack ID list after toggling `packId` to `checked`,
 * enforcing signed-only bundling, 25 MB cap, and preserving untouched bundled entries.
 */
export function computeNextBundledIds(
  currentIds: readonly string[],
  packId: string,
  checked: boolean,
  model: ModPacksPanelModel,
): { readonly ok: true; readonly nextIds: readonly string[] } | { readonly ok: false; readonly reason: string } {
  const row = model.rows.find((r) => r.id === packId);
  if (!row) return { ok: false, reason: `Unknown pack "${packId}".` };

  if (!checked) {
    return { ok: true, nextIds: currentIds.filter((id) => id !== packId) };
  }
  if (!row.bundleable) {
    return { ok: false, reason: row.disabledReason ?? `Pack "${packId}" cannot be bundled.` };
  }
  if (row.wouldExceedCap || (row.sizeBytes > 0 && model.budget.totalBytes + row.sizeBytes > model.budget.maxBytes)) {
    return {
      ok: false,
      reason: row.disabledReason ?? `Adding "${packId}" would exceed the ${model.budget.maxMbText} MB limit.`,
    };
  }
  if (currentIds.includes(packId)) {
    return { ok: true, nextIds: [...currentIds] };
  }
  return { ok: true, nextIds: [...currentIds, packId] };
}

/** Builds valid `companion.modPacks` metadata entries for all referenced packs with known `{ id, version, sha256 }`. */
export function buildCompanionModPackRefs(
  model: ModPacksPanelModel,
  catalogEntries?: readonly ModCatalogEntryView[],
): CompanionModPackRef[] {
  const urlById = new Map<string, string>();
  const shaById = new Map<string, string>();
  const verById = new Map<string, string>();
  for (const e of catalogEntries ?? []) {
    urlById.set(e.id, e.url);
    shaById.set(e.id, e.sha256);
    verById.set(e.id, e.version);
  }
  const refs: CompanionModPackRef[] = [];
  for (const row of model.rows) {
    const version = row.version ?? verById.get(row.id) ?? null;
    const sha256 = (row.sha256 ?? shaById.get(row.id) ?? '').toLowerCase();
    if (!version || !/^[0-9a-f]{64}$/.test(sha256)) continue;
    const url = urlById.get(row.id);
    refs.push({
      id: row.id,
      version,
      sha256,
      ...(url ? { url } : {}),
    });
  }
  return refs;
}

function injectStyles(): void {
  if (typeof document === 'undefined' || !document.head) return;
  if (document.head.querySelector(`style[${STYLE_ATTR}]`)) return;
  const style = document.createElement('style');
  style.setAttribute(STYLE_ATTR, '1');
  style.textContent = `
#ship-mod-packs { padding: 8px; border-top: 1px solid var(--line); display: flex; flex-direction: column; gap: 8px; }
#ship-mod-packs .mod-packs-head { display: flex; align-items: baseline; justify-content: space-between; gap: 8px; }
#ship-mod-packs .mod-packs-budget-text { font-size: 11px; color: var(--text-dim); font-variant-numeric: tabular-nums; }
#ship-mod-packs .mod-packs-budget-text.over { color: var(--problem); }
#ship-mod-packs .mod-packs-meter { height: 4px; background: var(--bg-field); border: 1px solid var(--line); border-radius: 2px; overflow: hidden; }
#ship-mod-packs .mod-packs-meter-fill { height: 100%; background: var(--accent); transition: width 120ms ease; }
#ship-mod-packs .mod-packs-meter-fill.over { background: var(--problem); }
#ship-mod-packs .mod-packs-note { font-size: 11px; color: var(--text-dim); margin: 0; }
#ship-mod-packs .mod-packs-error { font-size: 11px; color: var(--problem); margin: 0; }
#ship-mod-packs .mod-packs-list { display: flex; flex-direction: column; gap: 4px; }
#ship-mod-packs .mod-pack-row { display: flex; flex-direction: column; gap: 4px; padding: 8px; border-radius: 4px; background: var(--bg-field); border: 1px solid var(--line); }
#ship-mod-packs .mod-pack-top { display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; }
#ship-mod-packs .mod-pack-name { font-size: 12px; color: var(--text-strong); font-weight: 600; }
#ship-mod-packs .mod-pack-meta { font-size: 11px; color: var(--text-dim); }
#ship-mod-packs .mod-pack-badge { font-size: 11px; line-height: 16px; padding: 0 4px; border-radius: 2px; background: var(--bg-pressed); color: var(--text-dim); white-space: nowrap; }
#ship-mod-packs .mod-pack-badge[data-status='installed-signed'] { color: var(--ok); }
#ship-mod-packs .mod-pack-badge[data-status='installed-unsigned'] { color: var(--warning); }
#ship-mod-packs .mod-pack-badge[data-status='missing'] { color: var(--problem); }
#ship-mod-packs .mod-pack-badge[data-status='bundled-not-installed'] { color: var(--note); }
#ship-mod-packs .mod-pack-toggle { display: flex; align-items: center; gap: 8px; font-size: 11px; color: var(--text); cursor: pointer; }
#ship-mod-packs .mod-pack-toggle.disabled { color: var(--text-faint); cursor: default; }
#ship-mod-packs .mod-pack-reason { font-size: 11px; color: var(--text-dim); margin: 0; }
`;
  document.head.append(style);
}

export interface ModPacksPanelOptions {
  readonly registry?: ModFeatureRegistry;
  /** Optional override for persisting `companion.modPacks` metadata (defaults to `api.setModPacks` if exposed). */
  readonly onSyncCompanionModPacks?: (refs: readonly CompanionModPackRef[]) => Promise<void> | void;
}

interface ModsWindow {
  drydockMods?: {
    bundledPacksList?: () => Promise<{ ok: boolean; packs: readonly TabBundledPackView[]; totalBytes: number; maxBytes: number; dirty: boolean; installedSizes?: Readonly<Record<string, number>> }>;
    bundledPacksSet?: (packIds: readonly string[]) => Promise<{ ok: boolean; packs: readonly TabBundledPackView[]; totalBytes: number; maxBytes: number; reason?: string; installedSizes?: Readonly<Record<string, number>> }>;
    catalog?: () => Promise<{ entries: readonly ModCatalogEntryView[] }>;
    catalogFeatures?: () => Promise<ModFeatureCatalog>;
    status?: () => Promise<{ installed: readonly { id: string; signed: boolean; broken: string | null; manifest: { name: string; version: string; kind?: 'mod' | 'assets'; pack_type?: ModPackType } | null }[] }>;
  };
}

export class ModPacksPanel {
  readonly element = el('section');
  private readonly budgetText = el('span', 'mod-packs-budget-text');
  private readonly meterBar = el('div', 'mod-packs-meter');
  private readonly meterFill = el('div', 'mod-packs-meter-fill');
  private readonly errorEl = el('p', 'mod-packs-error');
  private readonly listEl = el('div', 'mod-packs-list');
  private readonly emptyEl = el('p', 'mod-packs-note', 'No mods or asset packs are referenced by this ship.');
  private readonly registry: ModFeatureRegistry;
  private readonly offs: (() => void)[] = [];
  private bundled: readonly TabBundledPackView[] = [];
  private bundledTotalBytes = 0;
  private maxBytes = MAX_BUNDLED_PACK_BYTES;
  private installedAssets = new Map<string, InstalledAssetPackInfo>();
  private installedModIds: string[] = [];
  private catalogEntries: readonly ModCatalogEntryView[] = [];
  private errorText = '';
  private busy = false;
  private disposed = false;

  constructor(private readonly ctx: WorkspaceContext, private readonly opts: ModPacksPanelOptions = {}) {
    injectStyles();
    this.registry = opts.registry ?? new ModFeatureRegistry();
    this.element.id = 'ship-mod-packs';
    this.element.setAttribute('aria-label', 'Ship Mods & Bundled Packs');

    const head = el('div', 'mod-packs-head');
    head.append(el('h2', '', 'Ship Mods & Bundled Packs'), this.budgetText);

    this.meterBar.setAttribute('role', 'progressbar');
    this.meterBar.setAttribute('aria-valuemin', '0');
    this.meterBar.setAttribute('aria-valuemax', '100');
    this.meterBar.append(this.meterFill);
    this.errorEl.hidden = true;

    const note = el(
      'p',
      'mod-packs-note',
      'Bundle signed asset packs inside the .SoH file for sharing (max 25.0 MB). Uninstalled bundled packs stay checked unless you uncheck them.',
    );

    this.element.append(head, this.meterBar, note, this.errorEl, this.emptyEl, this.listEl);

    const session = ctx.session;
    if (session?.host) {
      let host = session.host;
      let offHost = host.onChange(() => this.render());
      this.offs.push(
        () => offHost(),
        session.onState(() => {
          if (session.host !== host) {
            offHost();
            host = session.host;
            offHost = host.onChange(() => this.render());
            void this.refresh();
          }
        }),
      );
    }
    this.offs.push(this.registry.onChange(() => this.render()));

    this.render();
    void this.refresh();
  }

  dispose(): void {
    this.disposed = true;
    for (const off of this.offs) off();
    this.offs.length = 0;
    this.element.remove();
  }

  async refresh(): Promise<void> {
    const mods = (globalThis as unknown as ModsWindow).drydockMods;
    if (!mods) {
      this.render();
      return;
    }
    try {
      const [bundledRes, catalogRes, featuresRes, statusRes] = await Promise.all([
        mods.bundledPacksList?.().catch(() => null) ?? Promise.resolve(null),
        mods.catalog?.().catch(() => null) ?? Promise.resolve(null),
        mods.catalogFeatures?.().catch(() => null) ?? Promise.resolve(null),
        mods.status?.().catch(() => null) ?? Promise.resolve(null),
      ]);
      if (this.disposed) return;
      const bundledSizeById = new Map<string, number>();
      if (bundledRes?.ok) {
        this.bundled = bundledRes.packs;
        this.bundledTotalBytes = bundledRes.totalBytes;
        this.maxBytes = bundledRes.maxBytes || MAX_BUNDLED_PACK_BYTES;
        for (const p of bundledRes.packs) {
          if (typeof p.sizeBytes === 'number' && p.sizeBytes > 0) bundledSizeById.set(p.id, p.sizeBytes);
        }
        if (bundledRes.installedSizes) {
          for (const [id, sz] of Object.entries(bundledRes.installedSizes)) {
            if (typeof sz === 'number' && sz > 0) bundledSizeById.set(id, sz);
          }
        }
      }
      const featureSizeById = new Map<string, number>();
      if (featuresRes) {
        for (const entry of [
          ...featuresRes.voicePacks,
          ...featuresRes.klaxonPacks,
          ...featuresRes.modelPacks,
          ...featuresRes.displayPacks,
          ...(featuresRes.npcPacks ?? []),
        ]) {
          const sz = (entry as { readonly sizeBytes?: number }).sizeBytes;
          if (typeof sz === 'number' && sz > 0) featureSizeById.set(entry.id, sz);
        }
      }
      const catalogSizeById = new Map<string, ModCatalogEntryView>();
      if (catalogRes?.entries) {
        this.catalogEntries = catalogRes.entries;
        for (const e of catalogRes.entries) catalogSizeById.set(e.id, e);
      }
      if (statusRes?.installed) {
        this.installedModIds = statusRes.installed.filter((item) => item.broken === null).map((item) => item.id);
        this.registry.setInstalledModIds(this.installedModIds);
        const next = new Map<string, InstalledAssetPackInfo>();
        for (const item of statusRes.installed) {
          const m = item.manifest;
          if (!m || item.broken !== null || (m.kind ?? 'mod') !== 'assets' || !m.pack_type) continue;
          const cat = catalogSizeById.get(item.id);
          const sizeBytes = bundledSizeById.get(item.id) ?? featureSizeById.get(item.id) ?? cat?.size ?? 0;
          next.set(item.id, {
            id: item.id,
            name: m.name,
            version: m.version,
            packType: m.pack_type,
            signed: item.signed,
            sizeBytes,
            ...(cat?.sha256 ? { sha256: cat.sha256 } : {}),
          });
        }
        this.installedAssets = next;
      }
    } finally {
      if (!this.disposed) this.render();
    }
  }

  private currentModel(): ModPacksPanelModel {
    const host = this.ctx.session?.host;
    const referenced = host
      ? collectShipReferencedPacks(host.design, host.companion, this.registry, undefined, this.installedModIds)
      : [];
    return buildModPackPanelModel({
      referenced,
      catalog: this.registry.getCatalog(),
      bundled: this.bundled,
      installedAssets: this.installedAssets,
      totalBytesOverride: this.bundledTotalBytes,
      maxBytes: this.maxBytes,
    });
  }

  private async toggleBundle(packId: string, checked: boolean): Promise<void> {
    if (this.busy || this.disposed) return;
    const model = this.currentModel();
    const planned = computeNextBundledIds(model.bundledIds, packId, checked, model);
    if (!planned.ok) {
      this.errorText = planned.reason;
      this.render();
      return;
    }

    const mods = (globalThis as unknown as ModsWindow).drydockMods;
    if (!mods?.bundledPacksSet) {
      this.errorText = 'Pack bundling IPC is unavailable in this environment.';
      this.render();
      return;
    }

    this.busy = true;
    this.errorText = '';
    this.render();
    try {
      const res = await mods.bundledPacksSet(planned.nextIds);
      if (this.disposed) return;
      if (!res.ok) {
        this.errorText = res.reason ?? 'Failed to update bundled packs.';
        await this.refresh();
        return;
      }
      this.bundled = res.packs;
      this.bundledTotalBytes = res.totalBytes;
      this.maxBytes = res.maxBytes || MAX_BUNDLED_PACK_BYTES;
      const updatedModel = this.currentModel();
      await this.syncCompanionModPacks(buildCompanionModPackRefs(updatedModel, this.catalogEntries));
    } catch (err) {
      if (!this.disposed) this.errorText = err instanceof Error ? err.message : String(err);
    } finally {
      this.busy = false;
      if (!this.disposed) this.render();
    }
  }

  private async syncCompanionModPacks(refs: readonly CompanionModPackRef[]): Promise<void> {
    if (this.opts.onSyncCompanionModPacks) {
      await this.opts.onSyncCompanionModPacks(refs);
      return;
    }
    const host = this.ctx.session?.host;
    if (!host) return;
    try {
      await host.companionEdit(api.setModPacks(refs.length > 0 ? refs : null));
    } catch {
      // Leave bundled chunk state intact if companion metadata update is refused.
    }
  }

  render(): void {
    const model = this.currentModel();
    const { budget, rows } = model;

    this.budgetText.textContent = `${budget.usedMbText} / ${budget.maxMbText} MB`;
    this.budgetText.classList.toggle('over', budget.overBudget);
    this.meterBar.setAttribute('aria-valuenow', String(Math.round(budget.pct)));
    this.meterFill.style.width = `${budget.pct}%`;
    this.meterFill.classList.toggle('over', budget.overBudget);

    this.errorEl.hidden = this.errorText === '';
    this.errorEl.textContent = this.errorText;

    this.emptyEl.hidden = rows.length > 0;
    const children: HTMLElement[] = [];

    for (const row of rows) {
      const card = el('div', 'mod-pack-row');
      card.dataset.packId = row.id;

      const top = el('div', 'mod-pack-top');
      const left = el('div', '');
      left.append(
        el('span', 'mod-pack-name', row.name),
        ' ',
        el('span', 'mod-pack-meta', `(${row.id} · ${row.packType}${row.version ? ` v${row.version}` : ''})`),
      );
      const badge = el('span', 'mod-pack-badge', row.statusLabel);
      badge.dataset.status = row.status;
      top.append(left, badge);
      card.append(top);

      const toggleLabel = el('label', `mod-pack-toggle${row.disabled || this.busy ? ' disabled' : ''}`);
      const checkbox = el('input');
      checkbox.type = 'checkbox';
      checkbox.checked = row.checked;
      checkbox.disabled = row.disabled || this.busy;
      checkbox.dataset.bundlePack = row.id;
      checkbox.setAttribute('aria-label', `Bundle ${row.name} into .SoH`);
      checkbox.addEventListener('change', () => {
        void this.toggleBundle(row.id, checkbox.checked);
      });
      const sizeText = row.sizeBytes > 0 ? ` (${formatMb(row.sizeBytes)} MB)` : '';
      toggleLabel.append(checkbox, `Bundle into .SoH${sizeText}`);
      card.append(toggleLabel);

      if (row.disabledReason) {
        card.append(el('p', 'mod-pack-reason', row.disabledReason));
      }
      children.push(card);
    }

    this.listEl.replaceChildren(...children);
  }
}
