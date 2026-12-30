// SPDX-License-Identifier: MIT
// The displays of mods in the ship that runs: which faces have one, whose each is, and their pictures and scenes on the ship. The mods' own work is in a worker each (mod-link.ts).
//
// preview-mode.ts has one a run: `begin` when the ship is entered, `wants` and `follow` with the frames, `draw` before each picture, `end` on leaving. A ship without a tag asks for no mods, no worker and no
// 'modShip'. What can't be shown leaves its face as painted, with one line in Preview's notes.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import type { DisplayKind, ModPartMesh, PreviewBody, PreviewModShip, PreviewOutfitKind, TaggedFace } from '@drydock-soh/core-rs';
import type { FigureArchetypeAnswer } from '../../shared/doc-protocol';
import { displayFrame, displaySides, middleOf } from '../../shared/mods/frames';
import { FEED_MS, MOST_DISPLAYS } from '../../shared/mods/limits';
import type {
  DisplayDef,
  DisplayPackDef,
  ModArchetypeCmd,
  ModAssetPackData,
  ModClipCmd,
  ModDialogueCardCmd,
  ModPack,
  ModPictures,
  ModPlayerView,
  ModsFound,
  ModSpeechBubbleCmd,
  ModTaggedPartInfo,
  ModUiPromptCmd,
  ModWalkSnapshot,
  ShownDisplay,
} from '../../shared/mods/protocol';
import { TEXT } from '../../shared/text';
import {
  getDisplayProjection,
  parseDisplayPackJson,
  renderDisplayPackToCanvas,
  telemetryFromPreviewShip,
  type DisplayTelemetryState,
} from './display-pack-renderer';
import { decodePngToRgba } from '../../shared/mods/png-decode';
import type { ModMusicCmd } from '../../worker/mod-runner';
import { threeOf } from './between';
import { ModActors } from './mod-actors';
import { ModAudio, type MusicLoader } from './mod-audio';
import { ModEffectsManager } from './mod-effects';
import { startMod, type ModPort, type StageOptionFolderFn, type StartMod } from './mod-link';
import { PanelDrawing, panelSize } from './mod-panel';
import { hideSystemMarkerParts, isSystemMarkerGroup, SceneDrawing } from './mod-scene';

/** Above the ship's own glass (fight-view NEAR_EFFECTS = 2), below the marks before the eye (stations-view MARKS_ORDER = 1000). */
const MOD_SCENE_ORDER = 10;
const PACK_LIFT_FT = 0.005;

export interface DisplayPackInput {
  readonly def: DisplayPackDef;
  readonly images?: Readonly<Record<string, Uint8Array>>;
}

export interface ModDisplaysDeps {
  /** The design that runs. */
  readonly design: api.Design;
  /** What the pictures and scenes are hung in: the group that has the ship's frame. */
  readonly ship: THREE.Object3D;
  /** The mods there are (window.drydock.mods), asked for once a page. */
  mods(): Promise<ModsFound>;
  /** `displays.tagged` on the page's own core. With no kinds it still says which parts have a tag at all. */
  tagged(design: api.Design, kinds: readonly DisplayKind[]): readonly TaggedFace[];
  /** One line in Preview's notes, each only once a run. */
  note(text: string): void;
  /** What Drydock calls a part, for the notes. */
  name(part: number): string;
  readonly start?: StartMod;
  /** Optional API 1.1: enable starting ship-level mods (audio/effects/lights/parts) even with zero `#osd1-` tags. */
  readonly allowUntaggedMods?: boolean;
  /** Optional API 1.1: tagged part metadata provider for `osm_parts_tagged` and hiding `#osm1-x-sys-*` markers. */
  taggedParts?(design: api.Design, prefix: string): readonly ModTaggedPartInfo[];
  /** Optional API 1.1: signed read-only asset packs available to mods with `uses: ["packs"]` or `"audio"`. */
  readonly assetPacks?: readonly ModAssetPackData[];
  /** Optional Wave 2: pre-parsed declarative Display Packs (`displays.json`) keyed by pack ID. */
  readonly displayPacks?: ReadonlyMap<string, DisplayPackInput>;
  /** Optional API 1.1: injected audio engine and effects manager. */
  readonly audio?: ModAudio;
  readonly effects?: ModEffectsManager;
  /** Optional API 1.2: sandboxed option folder stager passed through to mod workers. */
  readonly stageOptionFolder?: StageOptionFolderFn;
  /** Optional API 1.2: sandboxed music reader for ModAudio's global music channel. */
  readonly readStagedMusic?: MusicLoader;
  /** Optional API 1.1: visibility callback for `osm_part_hide`. */
  readonly setPartVisible?: (partId: number, visible: boolean) => void;
  /** Optional API 1.1: lazy Hull/Mesh geometry extractor for `osm_part_mesh_of`. */
  partMesh?(design: api.Design, partId: number): ModPartMesh | null;
  /** Optional API 1.1: live ship Object3D lookup so animated part clones keep ship textures/materials. */
  readonly partObject?: (partId: number) => THREE.Object3D | null;
  /** Optional API 1.3: multi-archetype figure loader forwarded to `ModActors`. */
  figureArchetype?(
    speciesKey: string | null,
    body: PreviewBody,
    outfitKind: PreviewOutfitKind,
    outfitTexFile?: string | null,
    maskFile?: string | null,
  ): Promise<FigureArchetypeAnswer>;
  /** Optional API 1.3: user's chosen PreviewBody for multi-archetype species builds. */
  readonly body?: () => PreviewBody;
  /** Optional API 1.3 UI callbacks wired to Preview HUD / Chat (carrying owning modId). */
  readonly onPrompt?: (prompt: ModUiPromptCmd | null, modId: string) => void;
  readonly onCard?: (card: ModDialogueCardCmd, modId: string) => void;
  readonly onBubble?: (bubble: ModSpeechBubbleCmd, modId: string) => void;
  readonly onModStopped?: (modId: string) => void;
}

interface ActiveDisplay {
  readonly id: number;
  readonly modId: string;
  readonly shown: ShownDisplay;
  readonly middle: api.Vec3;
  readonly root: THREE.Group;
  readonly panel: PanelDrawing;
  readonly scene: SceneDrawing;
  hasScene: boolean;
}

interface LoadedDisplayPackEntry {
  readonly packId: string;
  readonly def: DisplayDef;
  readonly images: Map<string, CanvasImageSource>;
}

interface PendingFace {
  readonly face: TaggedFace;
  readonly hologram: boolean;
  readonly mod?: ModPack;
  readonly displayPack?: LoadedDisplayPackEntry;
}

function makePackCanvas(w: number, h: number): HTMLCanvasElement | OffscreenCanvas | null {
  if (typeof document !== 'undefined' && typeof document.createElement === 'function') {
    const c = document.createElement('canvas');
    c.width = w;
    c.height = h;
    return c;
  }
  if (typeof OffscreenCanvas !== 'undefined') return new OffscreenCanvas(w, h);
  return null;
}

class DisplayPackDrawing {
  readonly root: THREE.Group = new THREE.Group();
  readonly object: THREE.Object3D = new THREE.Group();
  private readonly canvas: HTMLCanvasElement | OffscreenCanvas | null;
  private readonly ctx: CanvasRenderingContext2D | null;
  private readonly texture: THREE.Texture;
  private readonly geometry: THREE.PlaneGeometry;
  private readonly material: THREE.MeshBasicMaterial;
  private readonly mesh: THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial>;
  private readonly spinRadPerSec: number;
  private startMs: number | null = null;

  constructor(
    readonly id: number,
    readonly face: TaggedFace,
    readonly entry: LoadedDisplayPackEntry,
    readonly pxW: number,
    readonly pxH: number,
  ) {
    this.root.name = `display pack ${entry.packId}:${entry.def.kind} ${id}`;
    this.root.matrixAutoUpdate = false;
    this.object.name = `display pack content ${entry.packId}:${entry.def.kind} ${id}`;
    const proj = getDisplayProjection(entry.def);
    const isHolo = proj.isHologram || face.holo === true;
    const raiseFt = (face.raise10 ?? 0) / 10;
    this.spinRadPerSec = (proj.spinDegS * Math.PI) / 180;

    this.object.matrixAutoUpdate = false;
    this.object.matrix.copy(threeOf(isHolo ? displayFrame(face) : face.toShip));
    this.object.updateMatrixWorld(true);
    this.root.add(this.object);

    this.canvas = makePackCanvas(pxW, pxH);
    this.ctx = this.canvas ? (this.canvas.getContext('2d') as CanvasRenderingContext2D | null) : null;
    this.texture = this.canvas ? new THREE.CanvasTexture(this.canvas as HTMLCanvasElement) : new THREE.Texture();
    this.texture.colorSpace = THREE.SRGBColorSpace;
    this.texture.minFilter = THREE.LinearFilter;
    this.texture.magFilter = THREE.LinearFilter;

    if (isHolo) {
      const [sideW] = displaySides(face);
      const planeH = proj.heightFt;
      const planeW = Math.max(0.1, sideW * (pxH > 0 ? pxW / pxH : 1) * (planeH / Math.max(0.1, face.heightFt || 1)));
      this.geometry = new THREE.PlaneGeometry(Math.min(planeW, Math.max(planeH * 2, sideW)), planeH);
      this.material = new THREE.MeshBasicMaterial({
        map: this.texture,
        transparent: true,
        opacity: proj.opacity,
        depthWrite: false,
        side: THREE.DoubleSide,
      });
      this.mesh = new THREE.Mesh(this.geometry, this.material);
      this.mesh.position.z = planeH * 0.5 + PACK_LIFT_FT + raiseFt;
      this.mesh.rotation.x = Math.PI / 2 + (proj.tiltDeg * Math.PI) / 180;
      this.mesh.renderOrder = MOD_SCENE_ORDER;
    } else {
      this.geometry = new THREE.PlaneGeometry(face.widthFt, face.heightFt);
      this.material = new THREE.MeshBasicMaterial({
        map: this.texture,
        transparent: true,
        depthWrite: false,
        side: THREE.DoubleSide,
      });
      this.mesh = new THREE.Mesh(this.geometry, this.material);
      this.mesh.position.z = PACK_LIFT_FT + raiseFt;
    }
    this.mesh.raycast = () => undefined;
    this.object.add(this.mesh);
  }

  render(state: DisplayTelemetryState): void {
    if (this.ctx) {
      renderDisplayPackToCanvas(this.entry.def, this.face.look, this.face.high, state, this.ctx, this.pxW, this.pxH, this.entry.images);
    }
    this.texture.needsUpdate = true;
  }

  tick(now: number): void {
    if (this.spinRadPerSec === 0) return;
    if (this.startMs === null) this.startMs = now;
    const elapsedSec = Math.max(0, (now - this.startMs) / 1000);
    this.mesh.rotation.z = elapsedSec * this.spinRadPerSec;
  }

  end(): void {
    this.object.removeFromParent();
    this.root.removeFromParent();
    this.geometry.dispose();
    this.material.dispose();
    this.texture.dispose();
  }
}

function defaultOptions(mod: ModPack): Record<string, string> {
  const out: Record<string, string> = {};
  for (const opt of mod.manifest.options) {
    const saved = mod.options?.[opt.id];
    const optType = opt.type ?? 'choice';
    if (optType === 'folder') {
      if (saved === '1') out[opt.id] = '1';
      continue;
    }
    if (optType === 'pack-ref') {
      const packOpt = opt as Extract<typeof opt, { type: 'pack-ref' }>;
      const val = saved !== undefined && saved !== '' ? saved : (packOpt.default ?? '');
      if (val !== '') out[opt.id] = val;
      continue;
    }
    const choiceOpt = opt as Extract<typeof opt, { choices: readonly { value: string; name: string }[]; default: string }>;
    out[opt.id] = saved !== undefined && choiceOpt.choices.some((c) => c.value === saved) ? saved : choiceOpt.default;
  }
  return out;
}

function refusalText(face: TaggedFace, partName: string): string {
  const r = TEXT.preview.mods.refused;
  switch (face.refused) {
    case 'version':
      return r.version(partName);
    case 'form':
      return r.form(partName);
    case 'pack':
      return r.pack(partName, face.kind, face.pack ?? '');
    case 'kind':
      return r.kind(partName, face.kind);
    case 'other':
      return r.other(partName);
    case 'unpainted':
      return r.unpainted(partName);
    case 'bent':
      return r.bent(partName);
    case 'outline':
      return r.outline(partName);
    case 'tilted':
      return r.tilted(partName);
    case 'many':
      return r.many(partName);
    default:
      return r.form(partName);
  }
}

export class ModDisplays {
  private readonly start: StartMod;
  private readonly noted = new Set<string>();
  private readonly ports = new Map<string, ModPort>();
  private readonly displays = new Map<number, ActiveDisplay>();
  private readonly packDisplays = new Map<number, DisplayPackDrawing>();
  private readonly systemMarkerParts = new Set<number>();
  private readonly runtimeHiddenParts = new Set<number>();
  private readonly createdBitmaps: ImageBitmap[] = [];
  readonly audio: ModAudio;
  readonly effects: ModEffectsManager;
  readonly actors: ModActors;
  private walkSnapshot: ModWalkSnapshot | null = null;
  private lastPlayerView: ModPlayerView | null = null;
  private readonly modArchetypeMap = new Map<string, Map<number, number>>();
  private readonly modClipMap = new Map<string, Map<number, number>>();
  private nextGlobalArchetypeHandle = 1;
  private nextGlobalClipHandle = 1;
  private promptOwnerModId: string | null = null;
  private cardOwnerModId: string | null = null;
  private pendingFaces: PendingFace[] | null = null;
  private pendingUntagged: ModPack[] = [];
  private discoveredPacks: readonly ModAssetPackData[] = [];
  private hideUnnamedSystems = false;
  private lastTelemetry: DisplayTelemetryState = {};
  private cachedTaggedParts: readonly ModTaggedPartInfo[] | undefined = undefined;
  private taggedPartsLoaded = false;
  private readonly portsWithTaggedParts = new Set<string>();
  private readonly tmpShipQuat = new THREE.Quaternion();
  private readonly tmpCamQuat = new THREE.Quaternion();
  private readonly tmpFwd = new THREE.Vector3();
  private readonly tmpUp = new THREE.Vector3();
  private readonly tmpMiddle = new THREE.Vector3();
  private readonly tmpEyeVec = new THREE.Vector3();
  private nextId = 1;
  private ended = false;
  private shipWaiting = false;
  private lastShipAsk = -Infinity;
  private lastNow = -Infinity;
  private currentNow = 0;
  private hullAsked = false;
  private lastAboard = true;

  constructor(private readonly d: ModDisplaysDeps) {
    this.start = d.start ?? startMod;
    this.audio = d.audio ?? new ModAudio(undefined, d.readStagedMusic ? { readStagedMusic: d.readStagedMusic } : undefined);
    const guardedSetPartVisible = d.setPartVisible
      ? (partId: number, visible: boolean): void => {
          // Never allow a mod to unhide `#osm1-x-sys-*` or `runtime_hidden` marker parts while Preview runs.
          if (visible && (this.systemMarkerParts.has(partId) || this.runtimeHiddenParts.has(partId))) {
            d.setPartVisible!(partId, false);
            return;
          }
          d.setPartVisible!(partId, visible);
        }
      : undefined;
    this.effects =
      d.effects ??
      new ModEffectsManager({
        ship: d.ship,
        setPartVisible: guardedSetPartVisible,
        partMesh: d.partMesh ? (partId) => d.partMesh!(d.design, partId) : undefined,
        partObject: d.partObject,
      });
    this.actors = new ModActors({
      scene: { addToRun: (obj) => d.ship.add(obj) },
      figureArchetype: d.figureArchetype,
      propAsset: (modId, handle) => this.effects.getMeshAsset(modId, handle),
    });
  }

  private getTaggedParts(): readonly ModTaggedPartInfo[] | undefined {
    if (!this.taggedPartsLoaded) {
      this.taggedPartsLoaded = true;
      const list = this.d.taggedParts ? this.d.taggedParts(this.d.design, '') : undefined;
      this.cachedTaggedParts = list;
      if (list) this.hideSystemMarkers(list.filter((tp) => isSystemMarkerGroup(tp.group)));
    }
    return this.cachedTaggedParts;
  }

  private hideSystemMarkers(parts?: readonly ModTaggedPartInfo[]): void {
    const list = parts ?? (this.d.taggedParts ? this.d.taggedParts(this.d.design, '#osm1-x-sys-') : []);
    if (list.length === 0) return;
    const ids = hideSystemMarkerParts(list, this.d.setPartVisible, this.d.partObject);
    for (const id of ids) this.systemMarkerParts.add(id);
  }

  private collectDisplayPacks(assetPacks: readonly ModAssetPackData[]): Map<string, LoadedDisplayPackEntry> {
    const out = new Map<string, LoadedDisplayPackEntry>();
    const registerPack = (packId: string, def: DisplayPackDef, rawImages?: Readonly<Record<string, Uint8Array>>): void => {
      const images = new Map<string, CanvasImageSource>();
      if (rawImages && typeof createImageBitmap === 'function' && typeof Blob === 'function') {
        for (const [file, bytes] of Object.entries(rawImages)) {
          if (!file.toLowerCase().endsWith('.png')) continue;
          const copy = new Uint8Array(bytes.byteLength);
          copy.set(bytes);
          void createImageBitmap(new Blob([copy], { type: 'image/png' })).then(
            (bmp) => {
              if (this.ended) {
                bmp.close();
                return;
              }
              this.createdBitmaps.push(bmp);
              images.set(file, bmp);
              for (const pd of this.packDisplays.values()) {
                if (pd.entry.packId === packId) pd.render(this.lastTelemetry);
              }
            },
            () => undefined,
          );
        }
      }
      for (const displayDef of def.displays) {
        const key = `${packId}:${displayDef.kind}`;
        if (!out.has(key)) out.set(key, { packId, def: displayDef, images });
      }
    };

    if (this.d.displayPacks) {
      for (const [packId, input] of this.d.displayPacks) {
        registerPack(packId, input.def, input.images);
      }
    }
    for (const pack of assetPacks) {
      if (pack.packType !== 'displays') continue;
      const jsonBytes = pack.files['displays.json'];
      if (!jsonBytes) continue;
      const parsed = parseDisplayPackJson(jsonBytes);
      if (!parsed) continue;
      registerPack(pack.id, parsed, pack.files);
    }
    return out;
  }

  /** Looks for tags, hides `#osm1-x-sys-*` markers, and where there are display tags (or when allowUntaggedMods is enabled) starts the matching mods and display packs. */
  begin(): void {
    if (this.ended) return;
    if (this.d.taggedParts) this.getTaggedParts();

    // Zero work when no part in the design carries a display tag and untagged API 1.1 mods are disabled.
    const hasDisplayTags = this.d.tagged(this.d.design, []).length > 0;
    if (!hasDisplayTags && !this.d.allowUntaggedMods) return;

    this.d.mods().then(
      (found) => {
        if (this.ended) return;
        for (const l of found.left) console.warn(`mod "${l.folder}" left out: ${l.why}`);
        this.discoveredPacks = found.assetPacks ?? [];
        this.hideUnnamedSystems = found.hideUnnamedSystems === true;
        const displayOwners = found.displayOwners ?? {};

        // Non-asset mods sorted alphabetically by id.
        const sorted = [...found.mods]
          .filter((m) => m.manifest.kind !== 'assets')
          .sort((a, b) => (a.manifest.id < b.manifest.id ? -1 : a.manifest.id > b.manifest.id ? 1 : 0));
        const modById = new Map<string, ModPack>(sorted.map((m) => [m.manifest.id, m]));

        // Unqualified `#osd1-` / `#osd2-`: consult `displayOwners[kind]` first, then alphabetical mod-id fallback.
        const byKind = new Map<string, { mod: ModPack; hologram: boolean }>();
        // Qualified `#osm1-<tag_id|mod.id>-<kind>`: supports shared `tag_id` across separate mods.
        const codeByTagAndKind = new Map<string, { mod: ModPack; hologram: boolean }>();
        const allKinds: DisplayKind[] = [];
        const seenAllKinds = new Set<string>();
        const pushKind = (kind: string, hologram: boolean): void => {
          if (seenAllKinds.has(kind)) return;
          seenAllKinds.add(kind);
          allKinds.push({ kind, hologram });
        };

        // Pass 1: apply explicit displayOwners overrides when the owning mod declares the kind.
        for (const [kindName, ownerId] of Object.entries(displayOwners)) {
          const ownerMod = modById.get(ownerId);
          const declared = ownerMod?.manifest.displays.find((d) => d.kind === kindName);
          if (ownerMod && declared && !byKind.has(kindName)) {
            byKind.set(kindName, { mod: ownerMod, hologram: declared.hologram });
            pushKind(declared.kind, declared.hologram);
          }
        }

        // Pass 2: alphabetical fallback for unqualified kinds, and register qualified tag_id/id routes.
        for (const mod of sorted) {
          const tagId = mod.manifest.tag_id;
          for (const kind of mod.manifest.displays) {
            if (!byKind.has(kind.kind)) {
              byKind.set(kind.kind, { mod, hologram: kind.hologram });
              pushKind(kind.kind, kind.hologram);
            }
            if (tagId) {
              const tagKey = `${tagId}:${kind.kind}`;
              if (!codeByTagAndKind.has(tagKey)) {
                codeByTagAndKind.set(tagKey, { mod, hologram: kind.hologram });
                pushKind(tagKey, kind.hologram);
              }
            }
            const idKey = `${mod.manifest.id}:${kind.kind}`;
            if (!codeByTagAndKind.has(idKey)) {
              codeByTagAndKind.set(idKey, { mod, hologram: kind.hologram });
              pushKind(idKey, kind.hologram);
            }
          }
        }

        // Register declarative Display Packs (`displays.json`) as `<pack>:<kind>` entries.
        const packEntries = this.collectDisplayPacks(this.d.assetPacks ?? this.discoveredPacks);
        const packKeys = [...packEntries.keys()].sort();
        for (const key of packKeys) {
          const entry = packEntries.get(key)!;
          pushKind(key, entry.def.hologram);
        }

        const usable: PendingFace[] = [];
        if (hasDisplayTags) {
          const faces = this.d.tagged(this.d.design, allKinds);
          for (const face of faces) {
            if (face.refused !== null) {
              this.noteOnce(refusalText(face, this.d.name(face.part)));
              continue;
            }
            if (face.pack !== null) {
              const qualKey = `${face.pack}:${face.kind}`;
              // Match displays.json packs first, then code mods by tag_id or mod.id.
              const packEntry = packEntries.get(qualKey);
              if (packEntry) {
                usable.push({ face, displayPack: packEntry, hologram: packEntry.def.hologram || face.holo === true });
                continue;
              }
              const codeOwner = codeByTagAndKind.get(qualKey);
              if (codeOwner) {
                usable.push({ face, mod: codeOwner.mod, hologram: codeOwner.hologram || face.holo === true });
                continue;
              }
              this.noteOnce(TEXT.preview.mods.refused.pack(this.d.name(face.part), face.kind, face.pack));
              continue;
            }
            const owner = byKind.get(face.kind);
            if (!owner) {
              this.noteOnce(TEXT.preview.mods.refused.kind(this.d.name(face.part), face.kind));
              continue;
            }
            usable.push({ face, mod: owner.mod, hologram: owner.hologram || face.holo === true });
          }
        }
        this.pendingFaces = usable;

        if (this.d.allowUntaggedMods) {
          this.pendingUntagged = sorted.filter((m) =>
            m.manifest.uses.some(
              (u) =>
                u === 'effects' ||
                u === 'audio' ||
                u === 'lights' ||
                u === 'parts' ||
                u === 'music' ||
                u === 'files' ||
                u === 'actors' ||
                u === 'world' ||
                u === 'ui' ||
                u === 'storage',
            ),
          );
        }

        // Hide all `runtime_hidden: true` placed marker boxes AFTER `this.d.mods()` resolves (outside kMaxAnimatedPerShip = 64).
        const hiddenPrefixes = new Set<string>();
        for (const mod of sorted) {
          const requiredPrefix = `#osm1-x-${mod.manifest.id}-`;
          for (const obj of mod.manifest.objects ?? []) {
            if (
              obj.runtime_hidden === true &&
              obj.tag?.family === 'custom' &&
              obj.tag.prefix.startsWith(requiredPrefix)
            ) {
              hiddenPrefixes.add(obj.tag.prefix);
            }
          }
        }
        if (hiddenPrefixes.size > 0) {
          const allTagged = this.getTaggedParts() ?? [];
          for (const tp of allTagged) {
            // Token-prefix match matching `core-rs/rust/src/preview/mod_tags.rs` (`trim_token(t).starts_with(prefix)`).
            let match = false;
            for (const raw of tp.group.split(/\s+/)) {
              const tok = raw.replace(/[,;)]+$/, '');
              for (const prefix of hiddenPrefixes) {
                if (tok.startsWith(prefix)) {
                  match = true;
                  break;
                }
              }
              if (match) break;
            }
            if (!match) continue;
            this.runtimeHiddenParts.add(tp.part);
            this.d.setPartVisible?.(tp.part, false);
            const obj = this.d.partObject?.(tp.part);
            if (obj) obj.visible = false;
          }
        }
      },
      (e: unknown) => {
        if (!this.ended) console.warn('mods could not be read', e);
      },
    );
  }

  /** Whether a 'modShip' is to be asked for now: a display, display pack, or ship-level mod is active, FEED_MS have passed since the last, and that one is answered. */
  wants(now: number): boolean {
    if (this.ended || (this.displays.size === 0 && this.packDisplays.size === 0 && this.ports.size === 0) || this.shipWaiting) return false;
    if (now - this.lastShipAsk < FEED_MS) return false;
    this.shipWaiting = true;
    return true;
  }

  /** Whether a 'modHull' is to be asked for now: once a run, when a mod with `shape` in its uses is active. */
  wantsHull(): boolean {
    if (this.ended || this.hullAsked) return false;
    const needed = [...this.ports.values()].some((p) => p.mod.manifest.uses.includes('shape'));
    if (!needed) return false;
    this.hullAsked = true;
    return true;
  }

  /** The answer to a 'modHull'. */
  hull(xyz: Float32Array): void {
    if (this.ended) return;
    for (const port of this.ports.values()) {
      if (port.mod.manifest.uses.includes('shape')) port.hull(xyz.slice());
    }
  }

  /** The answer to a 'modShip', for all mods and declarative display packs. */
  follow(ship: PreviewModShip, now: number): void {
    if (this.ended) return;
    this.shipWaiting = false;
    this.lastShipAsk = now;
    this.lastAboard = ship.aboard;
    const allTagged = this.getTaggedParts();
    if (this.packDisplays.size > 0) {
      this.lastTelemetry = telemetryFromPreviewShip(ship);
      for (const pd of this.packDisplays.values()) pd.render(this.lastTelemetry);
    }
    for (const [modId, port] of this.ports) {
      if (allTagged !== undefined && !this.portsWithTaggedParts.has(modId)) {
        this.portsWithTaggedParts.add(modId);
        port.feed(ship, allTagged);
      } else {
        port.feed(ship);
      }
    }
  }

  setCurrentRoom(roomName: string, nowMs = this.currentNow): void {
    this.effects.setCurrentRoom(roomName, nowMs);
  }

  /** API 1.3: forwards the static walk-geometry snapshot once per Preview run to active mod workers. */
  setWalkSnapshot(snapshot: ModWalkSnapshot): void {
    if (this.ended) return;
    this.walkSnapshot = snapshot;
    for (const port of this.ports.values()) {
      port.walkSnapshot?.(snapshot);
    }
  }

  /** API 1.3: forwards live player view/gaze pose to active `ui` mods and caches it for late starters. */
  setPlayerView(view: ModPlayerView): void {
    if (this.ended) return;
    this.lastPlayerView = view;
    for (const port of this.ports.values()) {
      if (port.mod.manifest.uses.includes('ui')) port.playerView?.(view);
    }
  }

  /** API 1.3: dispatches `OSM_EVENT_INTERACT (27)` or `OSM_EVENT_UI_CHOICE (28)` strictly to the owning active `ui` mod. */
  uiEvent(kind: 27 | 28, actorId: number, value: number, ownerMod?: string | null): void {
    if (this.ended || !ownerMod) return;
    const port = this.ports.get(ownerMod);
    if (port?.mod.manifest.uses.includes('ui')) port.uiEvent?.(kind, actorId, value);
  }

  resumeAudio(): void {
    if (!this.ended) this.audio.resume();
  }

  /** Before each picture: updates listener/effects, puts the scenes in order from back to front, and asks mods to draw. `high`: the view's height in pixels. */
  draw(camera: THREE.Camera, high: number, now: number): void {
    if (this.ended) return;
    const dtSec = Number.isFinite(this.lastNow) ? Math.max(0, Math.min(0.1, (now - this.lastNow) / 1000)) : 0;
    this.lastNow = now;
    this.currentNow = now;

    const eye = this.eyeInShip(camera);
    if (this.pendingFaces !== null) {
      const pending = this.pendingFaces;
      this.pendingFaces = null;
      this.openNearest(pending, eye);
    }
    if (this.pendingUntagged.length > 0) {
      const untagged = this.pendingUntagged;
      this.pendingUntagged = [];
      for (const mod of untagged) this.ensurePort(mod);
    }

    this.d.ship.getWorldQuaternion(this.tmpShipQuat).invert();
    camera.getWorldQuaternion(this.tmpCamQuat);
    const localQuat = this.tmpShipQuat.multiply(this.tmpCamQuat);
    const fwd = this.tmpFwd.set(0, 0, -1).applyQuaternion(localQuat);
    const up = this.tmpUp.set(0, 1, 0).applyQuaternion(localQuat);
    this.audio.setListener(eye, [fwd.x, fwd.y, fwd.z], [up.x, up.y, up.z]);
    this.effects.setViewerContext(eye, this.lastAboard);
    this.effects.tick(dtSec, now);
    this.actors.draw();

    for (const pd of this.packDisplays.values()) {
      const mat = this.effects.getPartTransform(pd.face.part);
      if (mat) pd.root.matrix.copy(mat);
      else pd.root.matrix.identity();
      pd.root.matrixWorldNeedsUpdate = true;
      pd.tick(now);
    }

    const withScenes: { d: ActiveDisplay; dist2: number }[] = [];
    for (const d of this.displays.values()) {
      const mat = this.effects.getPartTransform(d.shown.face.part);
      if (mat) d.root.matrix.copy(mat);
      else d.root.matrix.identity();
      d.root.matrixWorldNeedsUpdate = true;

      if (!d.hasScene) continue;
      this.tmpMiddle.set(d.middle[0], d.middle[1], d.middle[2]);
      if (mat) this.tmpMiddle.applyMatrix4(mat);
      const dx = this.tmpMiddle.x - eye[0];
      const dy = this.tmpMiddle.y - eye[1];
      const dz = this.tmpMiddle.z - eye[2];
      withScenes.push({ d, dist2: dx * dx + dy * dy + dz * dz });
    }
    // Farthest scene first.
    withScenes.sort((a, b) => b.dist2 - a.dist2);
    let order = MOD_SCENE_ORDER;
    for (const item of withScenes) order = item.d.scene.draw(camera, high, order);

    for (const [modId, port] of this.ports) {
      if (port.playingVoices) port.playingVoices(this.audio.activeVoiceIds(modId));
      port.draw(now, eye);
    }
  }

  /** Ends the workers, disposes display packs, audio/effects, and lets go of every picture. Again: nothing. */
  end(): void {
    if (this.ended) return;
    this.ended = true;
    this.pendingFaces = null;
    this.pendingUntagged = [];
    for (const port of this.ports.values()) port.end();
    this.ports.clear();
    this.portsWithTaggedParts.clear();
    for (const d of this.displays.values()) {
      d.scene.end();
      d.panel.end();
      d.root.removeFromParent();
    }
    this.displays.clear();
    for (const pd of this.packDisplays.values()) pd.end();
    this.packDisplays.clear();
    for (const bmp of this.createdBitmaps) bmp.close();
    this.createdBitmaps.length = 0;
    for (const id of this.systemMarkerParts) {
      if (this.d.setPartVisible) this.d.setPartVisible(id, true);
      else {
        const obj = this.d.partObject?.(id);
        if (obj) obj.visible = true;
      }
    }
    for (const id of this.runtimeHiddenParts) {
      if (this.d.setPartVisible) this.d.setPartVisible(id, true);
      else {
        const obj = this.d.partObject?.(id);
        if (obj) obj.visible = true;
      }
    }
    this.systemMarkerParts.clear();
    this.runtimeHiddenParts.clear();
    this.modArchetypeMap.clear();
    this.modClipMap.clear();
    this.promptOwnerModId = null;
    this.cardOwnerModId = null;
    this.d.onPrompt?.(null, '');
    this.d.onCard?.({ open: false }, '');
    this.actors.dispose();
    this.audio.dispose();
    this.effects.dispose();
  }

  private eyeInShip(camera: THREE.Camera): api.Vec3 {
    camera.updateMatrixWorld();
    this.tmpEyeVec.setFromMatrixPosition(camera.matrixWorld);
    this.d.ship.updateMatrixWorld();
    this.d.ship.worldToLocal(this.tmpEyeVec);
    return [this.tmpEyeVec.x, this.tmpEyeVec.y, this.tmpEyeVec.z];
  }

  private openNearest(faces: PendingFace[], eye: api.Vec3): void {
    const ranked = faces
      .map((item) => {
        const m = middleOf(item.face);
        const dx = m[0] - eye[0];
        const dy = m[1] - eye[1];
        const dz = m[2] - eye[2];
        return { item, middle: m, dist2: dx * dx + dy * dy + dz * dz };
      })
      .sort((a, b) => a.dist2 - b.dist2 || a.item.face.part - b.item.face.part);

    const open = ranked.slice(0, MOST_DISPLAYS);
    for (const extra of ranked.slice(MOST_DISPLAYS)) {
      this.noteOnce(TEXT.preview.mods.refused.many(this.d.name(extra.item.face.part)));
    }

    for (const { item, middle } of open) {
      const [dw, dh] = displaySides(item.face);
      const [pxW, pxH] = panelSize(dw, dh);
      if (item.displayPack) {
        const id = this.nextId++;
        const pd = new DisplayPackDrawing(id, item.face, item.displayPack, pxW, pxH);
        this.d.ship.add(pd.root);
        pd.render(this.lastTelemetry);
        this.packDisplays.set(id, pd);
        continue;
      }
      if (!item.mod) continue;
      const modId = item.mod.manifest.id;
      const port = this.ensurePort(item.mod);
      if (!port) continue;
      const id = this.nextId++;
      const shown: ShownDisplay = { id, face: item.face, hologram: item.hologram, pxW, pxH };
      const panel = new PanelDrawing(shown);
      const scene = new SceneDrawing(shown, panel.picture);
      const root = new THREE.Group();
      root.name = `mod display ${id}`;
      root.matrixAutoUpdate = false;
      root.add(panel.object, scene.object);
      this.d.ship.add(root);
      this.displays.set(id, { id, modId, shown, middle, root, panel, scene, hasScene: false });
      port.open(shown);
    }
  }

  private ensurePort(mod: ModPack): ModPort | null {
    const id = mod.manifest.id;
    const existing = this.ports.get(id);
    if (existing) return existing;
    try {
      const hears = {
        pictures: (p: ModPictures) => this.applyPictures(id, p),
        music: (cmds: readonly ModMusicCmd[]) => this.applyMusic(id, cmds),
        actorAssets: (archetypes: readonly ModArchetypeCmd[], clips: readonly ModClipCmd[]) =>
          this.applyActorAssets(id, archetypes, clips),
        stopped: (why: string) => this.stopMod(mod, why),
      };
      const packs = this.d.assetPacks ?? this.discoveredPacks;
      const port =
        this.hideUnnamedSystems || this.d.stageOptionFolder
          ? this.start(mod, defaultOptions(mod), hears, packs, {
              hideUnnamedSystems: this.hideUnnamedSystems,
              ...(this.d.stageOptionFolder ? { stageOptionFolder: this.d.stageOptionFolder } : {}),
            })
          : this.start(mod, defaultOptions(mod), hears, packs);
      this.ports.set(id, port);
      if (this.walkSnapshot) port.walkSnapshot?.(this.walkSnapshot);
      if (this.lastPlayerView && mod.manifest.uses.includes('ui')) port.playerView?.(this.lastPlayerView);
      return port;
    } catch (e) {
      console.warn(`mod "${id}" could not be started`, e);
      this.noteOnce(TEXT.preview.mods.cantStart(mod.manifest.name));
      return null;
    }
  }

  private applyPictures(modId: string, pictures: ModPictures): void {
    if (this.ended) return;
    for (const line of pictures.log) console.log(`[mod:${modId}] ${line}`);
    for (const p of pictures.panels) {
      const d = this.displays.get(p.id);
      if (d && d.modId === modId) d.panel.show(p.steps);
    }
    for (const s of pictures.scenes) {
      const d = this.displays.get(s.id);
      if (!d || d.modId !== modId) continue;
      const putsPanel = s.scene.pieces.some((piece) => piece.kind === 'panel');
      d.panel.onFace(!putsPanel);
      d.scene.show(s.scene);
      d.hasScene = s.scene.pieces.length > 0;
    }
    if (pictures.effects) {
      if (pictures.effects.audio) {
        this.audio.apply(modId, pictures.effects.audio, this.currentNow);
        const port = this.ports.get(modId);
        if (port?.playingVoices) port.playingVoices(this.audio.activeVoiceIds(modId));
      }
      this.effects.apply(modId, pictures.effects, this.currentNow);
    }
    if (pictures.archetypes || pictures.clips) {
      this.applyActorAssets(modId, pictures.archetypes ?? [], pictures.clips ?? []);
    }
    if (pictures.actors) {
      const archMap = this.modArchetypeMap.get(modId);
      const clipMap = this.modClipMap.get(modId);
      const remapped = pictures.actors.map((batch) => ({
        ...batch,
        instances: batch.instances.map((inst) => ({
          ...inst,
          archetype: archMap?.get(inst.archetype) ?? 0,
          clipA: inst.clipA > 0 ? (clipMap?.get(inst.clipA) ?? 0) : 0,
          clipB: inst.clipB > 0 ? (clipMap?.get(inst.clipB) ?? 0) : 0,
        })),
      }));
      this.actors.applyBatches(modId, remapped);
    }
    if (pictures.bubbles) {
      for (const b of pictures.bubbles) this.d.onBubble?.(b, modId);
    }
    if (pictures.prompt !== undefined) {
      if (pictures.prompt === null) {
        if (this.promptOwnerModId === modId) {
          this.promptOwnerModId = null;
          this.d.onPrompt?.(null, modId);
        }
      } else {
        this.promptOwnerModId = modId;
        this.d.onPrompt?.(pictures.prompt, modId);
      }
    }
    if (pictures.card !== undefined && pictures.card !== null) {
      if (!pictures.card.open) {
        if (this.cardOwnerModId === modId) {
          this.cardOwnerModId = null;
          this.d.onCard?.(pictures.card, modId);
        }
      } else {
        this.cardOwnerModId = modId;
        this.d.onCard?.(pictures.card, modId);
      }
    }
  }

  private applyActorAssets(
    modId: string,
    archetypes: readonly ModArchetypeCmd[],
    clips: readonly ModClipCmd[],
  ): void {
    if (this.ended) return;
    const port = this.ports.get(modId);
    if (clips.length > 0) {
      let cm = this.modClipMap.get(modId);
      if (!cm) {
        cm = new Map();
        this.modClipMap.set(modId, cm);
      }
      for (const c of clips) {
        const gHandle = this.nextGlobalClipHandle++;
        if (this.actors.registerClip(gHandle, c.bytes, c.file) === 1) {
          cm.set(c.handle, gHandle);
        }
      }
    }
    if (archetypes.length > 0) {
      let am = this.modArchetypeMap.get(modId);
      if (!am) {
        am = new Map();
        this.modArchetypeMap.set(modId, am);
      }
      for (const cmd of archetypes) {
        if (cmd.op === 'free') {
          const gHandle = am.get(cmd.handle);
          if (gHandle !== undefined) {
            am.delete(cmd.handle);
            this.actors.freeArchetype(gHandle);
          }
          continue;
        }
        const gHandle = this.nextGlobalArchetypeHandle++;
        am.set(cmd.handle, gHandle);
        if (cmd.op === 'createRig') {
          let pic: api.GamePicture | null = null;
          if (cmd.textureBytes && cmd.textureBytes.byteLength > 0) {
            const decoded = decodePngToRgba(cmd.textureBytes);
            if (decoded) pic = { w: decoded.width, h: decoded.height, px: decoded.rgba, repeat: false, mipmaps: false };
          }
          const ok = this.actors.registerRigArchetype(gHandle, cmd.osmmBytes, pic) === 1;
          if (!ok) am.delete(cmd.handle);
          port?.archetypeReady?.(cmd.handle, ok);
        } else {
          const body = this.d.body ? this.d.body() : 'default';
          const extraPictures: Record<string, api.GamePicture> = {};
          const texFile = cmd.outfitTexFile || cmd.desc.outfitTexFile || null;
          const maskFile = cmd.outfitMaskFile || null;
          if (texFile && cmd.outfitTexBytes && cmd.outfitTexBytes.byteLength > 0) {
            const decoded = decodePngToRgba(cmd.outfitTexBytes);
            if (decoded) {
              extraPictures[texFile] = { w: decoded.width, h: decoded.height, px: decoded.rgba, repeat: true, mipmaps: false };
            }
          }
          if (maskFile && cmd.outfitMaskBytes && cmd.outfitMaskBytes.byteLength > 0) {
            const decoded = decodePngToRgba(cmd.outfitMaskBytes);
            if (decoded) {
              extraPictures[maskFile] = { w: decoded.width, h: decoded.height, px: decoded.rgba, repeat: true, mipmaps: false };
            }
          }
          void this.actors
            .registerSpeciesArchetype(gHandle, cmd.desc.speciesKey || null, cmd.desc.outfitKind, body, {
              outfitTexFile: texFile,
              maskFile,
              extraPictures,
              accentPrimary: cmd.desc.accentRgbaPrimary,
              accentSecondary: cmd.desc.accentRgbaSecondary,
            })
            .then((res) => {
              const ok = res === 1;
              if (this.ended || this.modArchetypeMap.get(modId) !== am || am.get(cmd.handle) !== gHandle) {
                if (ok) this.actors.freeArchetype(gHandle);
                return;
              }
              if (!ok) am.delete(cmd.handle);
              this.ports.get(modId)?.archetypeReady?.(cmd.handle, ok);
            });
        }
      }
    }
  }

  private applyMusic(modId: string, cmds: readonly ModMusicCmd[]): void {
    if (this.ended) return;
    for (const cmd of cmds) {
      if (cmd.op === 'play') {
        this.audio.playMusic(`${modId}:${cmd.option}`, cmd.name, cmd.gain, cmd.fadeS, cmd.loop);
      } else {
        this.audio.stopMusic(cmd.fadeS);
      }
    }
  }

  private stopMod(mod: ModPack, why: string): void {
    if (this.ended) return;
    const id = mod.manifest.id;
    if (!this.ports.has(id)) return;
    console.warn(`mod "${id}" stopped: ${why}`);
    this.ports.delete(id);
    this.portsWithTaggedParts.delete(id);
    this.audio.stopMod(id);
    this.effects.stopMod(id);
    this.actors.stopMod(id);
    const am = this.modArchetypeMap.get(id);
    if (am) {
      for (const gHandle of am.values()) this.actors.freeArchetype(gHandle);
      this.modArchetypeMap.delete(id);
    }
    const cm = this.modClipMap.get(id);
    if (cm) {
      for (const gHandle of cm.values()) this.actors.freeClip(gHandle);
      this.modClipMap.delete(id);
    }
    if (this.promptOwnerModId === id) {
      this.promptOwnerModId = null;
      this.d.onPrompt?.(null, id);
    }
    if (this.cardOwnerModId === id) {
      this.cardOwnerModId = null;
      this.d.onCard?.({ open: false }, id);
    }
    this.d.onModStopped?.(id);
    this.noteOnce(TEXT.preview.mods.stopped(mod.manifest.name));
    for (const [did, d] of this.displays) {
      if (d.modId !== id) continue;
      d.scene.end();
      d.panel.end();
      d.root.removeFromParent();
      this.displays.delete(did);
    }
    this.syncDisplayTransforms();
  }

  private syncDisplayTransforms(): void {
    for (const d of this.displays.values()) {
      const mat = this.effects.getPartTransform(d.shown.face.part);
      if (mat) d.root.matrix.copy(mat);
      else d.root.matrix.identity();
      d.root.matrixWorldNeedsUpdate = true;
    }
    for (const pd of this.packDisplays.values()) {
      const mat = this.effects.getPartTransform(pd.face.part);
      if (mat) pd.root.matrix.copy(mat);
      else pd.root.matrix.identity();
      pd.root.matrixWorldNeedsUpdate = true;
    }
  }

  private noteOnce(text: string): void {
    if (this.noted.has(text)) return;
    this.noted.add(text);
    this.d.note(text);
  }
}
