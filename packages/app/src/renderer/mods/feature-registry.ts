// SPDX-License-Identifier: MIT
// Live Editor ModFeatureRegistry: consumes ModFeatureCatalog, registers declared objects[] and behaviors[],
// and auto-synthesizes placeable objects & attachable behaviors for code-mod displays[], displays.json packs,
// and models.json rigs so every enabled mod feature works uniformly across all Drydock workspaces.
import type {
  DisplayDef,
  DisplayLookDef,
  ModBehaviorDef,
  ModFeatureCatalog,
  ModFeatureModEntry,
  ModFeatureSource,
  ModObjectDef,
  ModParamDef,
  ModelRigSummary,
} from '../../shared/mods/protocol';

export interface RegisteredModMeta {
  readonly qualifiedId: string;
  readonly modId: string;
  readonly tagId?: string;
  readonly modName: string;
  readonly version: string;
  readonly signed: boolean;
  readonly source: ModFeatureSource;
  readonly synthesized: boolean;
}

export type ModFeatureModEntryWithTagId = ModFeatureModEntry & {
  readonly tag_id?: string;
};

export interface RegisteredModObject extends ModObjectDef, RegisteredModMeta {}
export interface RegisteredModBehavior extends ModBehaviorDef, RegisteredModMeta {}

export interface RegisteredDisplayKind {
  readonly key: string;
  readonly packId: string | null;
  readonly tagId?: string | null;
  readonly kind: string;
  readonly name: string;
  readonly modId: string;
  readonly modName: string;
  readonly version: string;
  readonly hologram: boolean;
  readonly source: ModFeatureSource;
  readonly signed: boolean;
  readonly looks?: readonly DisplayLookDef[];
  readonly def?: DisplayDef;
  readonly images?: Readonly<Record<string, Uint8Array>>;
}

export interface RegisteredModelRig extends ModelRigSummary {
  readonly modName: string;
  readonly version: string;
  readonly signed: boolean;
  readonly source: ModFeatureSource;
  readonly meshes?: Readonly<Record<string, Uint8Array>>;
  readonly textures?: Readonly<Record<string, Uint8Array>>;
  readonly clips?: Readonly<Record<string, Uint8Array>>;
}

export interface CustomTagMatcher {
  readonly prefix: string;
  readonly behavior: RegisteredModBehavior;
}

export type ModFeatureEntry =
  | RegisteredModObject
  | RegisteredModBehavior
  | RegisteredDisplayKind
  | RegisteredModelRig;

export const EMPTY_MOD_FEATURE_CATALOG: ModFeatureCatalog = Object.freeze({
  mods: [],
  displayPacks: [],
  modelPacks: [],
  voicePacks: [],
  klaxonPacks: [],
  npcPacks: [],
});

/**
 * Resolves the mod ID owning a custom `#osm1-x-<rest>` tag using longest-prefix matching
 * against `knownModIds` (preventing hyphenated IDs like `immersive-npcs` from splitting at
 * the first `-` into `immersive`). Ignores canonical `#osm1-x-sys-*` system markers.
 */
export function matchCustomModId(tag: string, knownModIds: Iterable<string> = []): string | null {
  if (!tag.startsWith('#osm1-x-')) return null;
  const rest = tag.slice('#osm1-x-'.length);
  if (rest.length === 0 || rest === 'sys' || rest.startsWith('sys-')) return null;
  let best: string | null = null;
  for (const id of knownModIds) {
    if (!id || id === 'sys') continue;
    if (rest === id || rest.startsWith(`${id}-`)) {
      if (best === null || id.length > best.length) best = id;
    }
  }
  if (best !== null) return best;
  const dash = rest.indexOf('-');
  const first = dash > 0 ? rest.slice(0, dash) : rest;
  return first.length > 0 && first !== 'sys' ? first : null;
}

interface InstalledStatusResponse {
  readonly installed: readonly { readonly id: string; readonly broken: string | null }[];
}

function defaultStatusLoader(): Promise<InstalledStatusResponse | null> {
  const fn = (globalThis as unknown as CatalogWindow).drydockMods?.status;
  if (!fn) return Promise.resolve(null);
  return fn().catch(() => null);
}

interface CatalogWindow {
  drydockMods?: {
    catalogFeatures?: () => Promise<ModFeatureCatalog>;
    status?: () => Promise<InstalledStatusResponse>;
  };
}

function defaultCatalogLoader(): Promise<ModFeatureCatalog> {
  const fn = (globalThis as unknown as CatalogWindow).drydockMods?.catalogFeatures;
  if (!fn) return Promise.resolve(EMPTY_MOD_FEATURE_CATALOG);
  return fn();
}

function titleFromId(id: string): string {
  return id
    .split(/[-_]+/)
    .filter((p) => p.length > 0)
    .map((p) => p[0]!.toUpperCase() + p.slice(1))
    .join(' ');
}

function displayParams(looks?: readonly DisplayLookDef[]): readonly ModParamDef[] {
  const lookParam: ModParamDef =
    looks && looks.length > 0
      ? {
          id: 'look',
          name: 'Look',
          type: 'choice',
          choices: looks.map((l, idx) => ({ value: String(idx), name: l.name ?? `Look ${idx}` })),
          default: '0',
        }
      : {
          id: 'look',
          name: 'Look',
          type: 'number',
          min: 0,
          max: 99,
          step: 1,
          default: 0,
        };
  return [
    lookParam,
    { id: 'high', name: 'High Contrast', type: 'toggle', default: false, on_token: 'h' },
    { id: 'scale', name: 'Scale', type: 'range', min: 10, max: 500, step: 5, default: 100, unit: '%' },
    { id: 'up', name: 'Rise Up (Level)', type: 'toggle', default: false, on_token: '-up' },
  ];
}

function rigSizeFt(rig: ModelRigSummary): readonly [number, number, number] {
  const sx = Math.max(0.5, rig.boundsMax[0] - rig.boundsMin[0]);
  const sy = Math.max(0.5, rig.boundsMax[1] - rig.boundsMin[1]);
  const sz = Math.max(0.5, rig.boundsMax[2] - rig.boundsMin[2]);
  return [sx, sy, sz];
}

function displayObjectDef(opts: {
  id: string;
  name: string;
  description: string;
  hologram: boolean;
  prefix: string;
  looks?: readonly DisplayLookDef[];
}): ModObjectDef {
  return {
    id: opts.id,
    name: opts.name,
    description: opts.description,
    category: 'displays',
    icon: opts.hologram ? 'hologram' : 'display',
    placement: opts.hologram ? 'floor' : 'wall',
    attach_filter: opts.hologram ? 'level-quad' : 'flat-quad',
    default_size_ft: opts.hologram ? [4, 4, 0.25] : [4, 2.5, 0.1],
    fallback: opts.hologram ? 'hologram' : 'panel',
    gizmo: { kind: opts.hologram ? 'hologram' : 'panel' },
    tag: {
      family: 'display',
      prefix: opts.prefix,
      format: `${opts.prefix}[-{look}][{high}][-z{scale}][{up}]`,
    },
    params: displayParams(opts.looks),
  };
}

function modelObjectDef(rig: ModelRigSummary, modName: string): ModObjectDef {
  const prefix = `#osm1-model-${rig.packId}-${rig.rigId}`;
  return {
    id: `model-${rig.rigId}`,
    name: rig.name,
    description: `Custom 3D rig "${rig.name}" from ${modName} (${rig.nodeCount} nodes, ${rig.triangleCount} tris).`,
    category: 'models',
    icon: 'model',
    placement: 'floor',
    attach_filter: 'any',
    default_size_ft: rigSizeFt(rig),
    fallback: 'model-bounds',
    gizmo: { kind: 'model' },
    tag: {
      family: 'model',
      prefix,
      format: `${prefix}[-t{trigger}]`,
    },
    params: [
      { id: 'trigger', name: 'Trigger', type: 'trigger', default: 'always' },
    ],
  };
}

export class ModFeatureRegistry {
  private catalog: ModFeatureCatalog = EMPTY_MOD_FEATURE_CATALOG;
  private objects: RegisteredModObject[] = [];
  private behaviors: RegisteredModBehavior[] = [];
  private displayKinds: RegisteredDisplayKind[] = [];
  private modelRigs: RegisteredModelRig[] = [];
  private customMatchers: CustomTagMatcher[] = [];
  private modsByTagId = new Map<string, ModFeatureModEntryWithTagId[]>();
  private byId = new Map<string, ModFeatureEntry>();
  private installedModIds: string[] = [];
  private readonly listeners = new Set<() => void>();
  private readonly loader: () => Promise<ModFeatureCatalog>;
  private readonly statusLoader: (() => Promise<InstalledStatusResponse | null>) | null;

  constructor(
    loader?: () => Promise<ModFeatureCatalog>,
    initialCatalog?: ModFeatureCatalog,
    statusLoader?: () => Promise<InstalledStatusResponse | null>,
  ) {
    this.loader = loader ?? defaultCatalogLoader;
    this.statusLoader = statusLoader ?? (loader ? null : defaultStatusLoader);
    if (initialCatalog) {
      this.rebuild(initialCatalog);
    }
  }

  getCatalog(): ModFeatureCatalog {
    return this.catalog;
  }

  getObjects(): readonly RegisteredModObject[] {
    return this.objects;
  }

  getBehaviors(): readonly RegisteredModBehavior[] {
    return this.behaviors;
  }

  getDisplayKinds(): readonly RegisteredDisplayKind[] {
    return this.displayKinds;
  }

  getModelRigs(): readonly RegisteredModelRig[] {
    return this.modelRigs;
  }

  getCustomTagMatchers(): readonly CustomTagMatcher[] {
    return this.customMatchers;
  }

  getModsByTagId(tagId: string): readonly ModFeatureModEntryWithTagId[] {
    return this.modsByTagId.get(tagId) ?? [];
  }

  resolveDisplayByTag(pack: string | null, kind: string): RegisteredDisplayKind | undefined {
    const exact = this.displayKinds.find((d) => d.packId === pack && d.kind === kind);
    if (exact) return exact;
    if (pack !== null) {
      // Backwards compatibility for `#osm1-<mod.id>-<kind>` when a code mod uses a short `tag_id` (e.g. `displays` -> `dd`).
      return this.displayKinds.find((d) => d.kind === kind && (d.tagId === pack || d.modId === pack));
    }
    // Backwards compatibility for unqualified `#osd1-<kind>` / `#osd2-<kind>` routed to code-mod displays.
    return this.displayKinds.find((d) => d.kind === kind && (d.packId === null || d.tagId != null));
  }

  getById(id: string): ModFeatureEntry | undefined {
    return this.byId.get(id);
  }

  /** Records all installed mod/pack IDs (including disabled opt-in mods) for longest-prefix tag matching. */
  setInstalledModIds(ids: readonly string[]): void {
    this.installedModIds = [...new Set(ids.filter((id) => id.length > 0))];
  }

  getInstalledModIds(): readonly string[] {
    return this.installedModIds;
  }

  /** Returns all known mod and pack IDs from the active catalog plus recorded installed mod IDs. */
  getKnownModIds(): readonly string[] {
    const ids = new Set<string>(this.installedModIds);
    for (const m of this.catalog.mods) ids.add(m.id);
    for (const p of this.catalog.displayPacks) ids.add(p.id);
    for (const p of this.catalog.modelPacks) ids.add(p.id);
    for (const p of this.catalog.voicePacks) ids.add(p.id);
    for (const p of this.catalog.klaxonPacks) ids.add(p.id);
    for (const p of this.catalog.npcPacks ?? []) ids.add(p.id);
    return [...ids];
  }

  async refresh(): Promise<ModFeatureCatalog> {
    const [next, status] = await Promise.all([
      this.loader(),
      this.statusLoader ? this.statusLoader().catch(() => null) : Promise.resolve(null),
    ]);
    if (status?.installed) {
      this.setInstalledModIds(status.installed.filter((m) => m.broken === null).map((m) => m.id));
    }
    this.rebuild(next);
    this.emitChange();
    return next;
  }

  /** Directly replace the active catalog and notify listeners (useful for tests or push updates). */
  setCatalog(next: ModFeatureCatalog): void {
    this.rebuild(next);
    this.emitChange();
  }

  onChange(cb: () => void): () => void {
    this.listeners.add(cb);
    return () => {
      this.listeners.delete(cb);
    };
  }

  private emitChange(): void {
    for (const cb of [...this.listeners]) {
      cb();
    }
  }

  private rebuild(catalog: ModFeatureCatalog): void {
    this.catalog = catalog;
    const objects: RegisteredModObject[] = [];
    const behaviors: RegisteredModBehavior[] = [];
    const displayKinds: RegisteredDisplayKind[] = [];
    const modelRigs: RegisteredModelRig[] = [];
    const modsByTagId = new Map<string, ModFeatureModEntryWithTagId[]>();
    const byId = new Map<string, ModFeatureEntry>();

    const registerObject = (entry: RegisteredModObject): void => {
      objects.push(entry);
      byId.set(entry.qualifiedId, entry);
      if (!byId.has(entry.id)) byId.set(entry.id, entry);
    };

    const registerBehavior = (entry: RegisteredModBehavior): void => {
      behaviors.push(entry);
      byId.set(entry.qualifiedId, entry);
      if (!byId.has(entry.id)) byId.set(entry.id, entry);
    };

    // 1. Code mods: declared objects[]/behaviors[] plus auto-synthesized displays[].
    for (const rawMod of catalog.mods) {
      const mod = rawMod as ModFeatureModEntryWithTagId;
      const explicitTagId = mod.tag_id?.trim().toLowerCase() || undefined;
      const effectiveTagId = explicitTagId;
      const routingTagId = effectiveTagId ?? mod.id;
      const tagGroup = modsByTagId.get(routingTagId) ?? [];
      tagGroup.push(mod);
      modsByTagId.set(routingTagId, tagGroup);

      const baseMeta = {
        modId: mod.id,
        ...(effectiveTagId ? { tagId: effectiveTagId } : {}),
        modName: mod.name,
        version: mod.version,
        signed: mod.signed,
        source: mod.source,
      };
      const declaredObjPrefixes = new Set<string>();
      const declaredBehPrefixes = new Set<string>();

      for (const obj of mod.objects) {
        if (obj.tag.family === 'display') declaredObjPrefixes.add(obj.tag.prefix);
        registerObject({
          ...obj,
          ...baseMeta,
          qualifiedId: `${mod.id}:${obj.id}`,
          synthesized: false,
        });
      }

      for (const beh of mod.behaviors) {
        if (beh.tag.family === 'display') declaredBehPrefixes.add(beh.tag.prefix);
        registerBehavior({
          ...beh,
          ...baseMeta,
          qualifiedId: `${mod.id}:${beh.id}`,
          synthesized: false,
        });
      }

      for (const d of mod.displays) {
        const key = effectiveTagId ? `${effectiveTagId}:${d.kind}` : d.kind;
        const prefix = effectiveTagId ? `#osm1-${effectiveTagId}-${d.kind}` : `#osd1-${d.kind}`;
        const displayEntry: RegisteredDisplayKind = {
          key,
          packId: effectiveTagId ?? null,
          ...(effectiveTagId ? { tagId: effectiveTagId } : {}),
          kind: d.kind,
          name: titleFromId(d.kind),
          modId: mod.id,
          modName: mod.name,
          version: mod.version,
          hologram: d.hologram,
          source: mod.source,
          signed: mod.signed,
        };
        displayKinds.push(displayEntry);
        byId.set(displayEntry.key, displayEntry);
        if (effectiveTagId) {
          const legacyKey = `${mod.id}:${d.kind}`;
          if (!byId.has(legacyKey)) byId.set(legacyKey, displayEntry);
          if (!byId.has(d.kind)) byId.set(d.kind, displayEntry);
        }

        const def = displayObjectDef({
          id: `display-${d.kind}`,
          name: displayEntry.name,
          description: d.hologram
            ? `Hologram projection "${displayEntry.name}" from ${mod.name}.`
            : `Display panel "${displayEntry.name}" from ${mod.name}.`,
          hologram: d.hologram,
          prefix,
        });
        const qualifiedId = `${mod.id}:${def.id}`;
        if (!declaredObjPrefixes.has(prefix) && !byId.has(qualifiedId)) {
          registerObject({ ...def, ...baseMeta, qualifiedId, synthesized: true });
        }
        if (!declaredBehPrefixes.has(prefix)) {
          const behQualifiedId = `${mod.id}:beh-${def.id}`;
          const behEntry: RegisteredModBehavior = {
            ...def,
            ...baseMeta,
            qualifiedId: byId.has(qualifiedId) ? behQualifiedId : qualifiedId,
            synthesized: true,
          };
          behaviors.push(behEntry);
          if (!byId.has(behEntry.qualifiedId)) byId.set(behEntry.qualifiedId, behEntry);
        }
      }
    }

    // 2. Display packs (displays.json): register each kind + auto-synthesize object & behavior.
    for (const packEntry of catalog.displayPacks) {
      const baseMeta = {
        modId: packEntry.id,
        modName: packEntry.name,
        version: packEntry.version,
        signed: packEntry.signed,
        source: packEntry.source,
      };
      for (const d of packEntry.pack.displays) {
        const key = `${packEntry.id}:${d.kind}`;
        const displayEntry: RegisteredDisplayKind = {
          key,
          packId: packEntry.id,
          kind: d.kind,
          name: d.name,
          modId: packEntry.id,
          modName: packEntry.name,
          version: packEntry.version,
          hologram: d.hologram,
          source: packEntry.source,
          signed: packEntry.signed,
          looks: d.looks,
          def: d,
          ...(packEntry.images ? { images: packEntry.images } : {}),
        };
        displayKinds.push(displayEntry);
        byId.set(key, displayEntry);

        const prefix = `#osm1-${packEntry.id}-${d.kind}`;
        const def = displayObjectDef({
          id: `display-${d.kind}`,
          name: d.name,
          description: d.hologram
            ? `Hologram "${d.name}" from display pack ${packEntry.name}.`
            : `Display "${d.name}" from display pack ${packEntry.name}.`,
          hologram: d.hologram,
          prefix,
          looks: d.looks,
        });
        const qualifiedId = `${packEntry.id}:${def.id}`;
        registerObject({ ...def, ...baseMeta, qualifiedId, synthesized: true });
        behaviors.push({ ...def, ...baseMeta, qualifiedId, synthesized: true });
      }
    }

    // 3. Model packs (models.json): register each rig + auto-synthesize object & behavior.
    for (const modelEntry of catalog.modelPacks) {
      const baseMeta = {
        modId: modelEntry.id,
        modName: modelEntry.name,
        version: modelEntry.version,
        signed: modelEntry.signed,
        source: modelEntry.source,
      };
      for (const rigSummary of modelEntry.rigSummaries) {
        const key = `${rigSummary.packId}:${rigSummary.rigId}`;
        const rigEntry: RegisteredModelRig = {
          ...rigSummary,
          modName: modelEntry.name,
          version: modelEntry.version,
          signed: modelEntry.signed,
          source: modelEntry.source,
          ...(modelEntry.meshes ? { meshes: modelEntry.meshes } : {}),
          ...(modelEntry.textures ? { textures: modelEntry.textures } : {}),
          ...(modelEntry.clips ? { clips: modelEntry.clips } : {}),
        };
        modelRigs.push(rigEntry);
        byId.set(key, rigEntry);

        const def = modelObjectDef(rigSummary, modelEntry.name);
        const qualifiedId = `${modelEntry.id}:${def.id}`;
        registerObject({ ...def, ...baseMeta, qualifiedId, synthesized: true });
        behaviors.push({ ...def, ...baseMeta, qualifiedId, synthesized: true });
      }
    }

    // Build custom tag matchers from registered custom behaviors (and custom objects without a behavior).
    const matcherMap = new Map<string, RegisteredModBehavior>();
    for (const beh of behaviors) {
      if (beh.tag.family === 'custom' && beh.tag.prefix.startsWith('#osm1-x-')) {
        if (!matcherMap.has(beh.tag.prefix)) {
          matcherMap.set(beh.tag.prefix, beh);
        }
      }
    }
    for (const obj of objects) {
      if (obj.tag.family === 'custom' && obj.tag.prefix.startsWith('#osm1-x-')) {
        if (!matcherMap.has(obj.tag.prefix)) {
          matcherMap.set(obj.tag.prefix, obj);
        }
      }
    }
    const customMatchers = [...matcherMap.entries()]
      .map(([prefix, behavior]): CustomTagMatcher => ({ prefix, behavior }))
      .sort((a, b) => b.prefix.length - a.prefix.length);

    this.objects = objects;
    this.behaviors = behaviors;
    this.displayKinds = displayKinds;
    this.modelRigs = modelRigs;
    this.customMatchers = customMatchers;
    this.modsByTagId = modsByTagId;
    this.byId = byId;
  }
}
