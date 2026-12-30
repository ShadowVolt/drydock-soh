// SPDX-License-Identifier: MIT
// A mod's thread as the page sees it: one that answers, or one that is ended.
import type { Vec3 } from '@drydock-soh/core/api';
import type { PreviewModShip } from '@drydock-soh/core-rs';
import { ANSWER_MS, START_MS } from '../../shared/mods/limits';
import type {
  ModArchetypeCmd,
  ModAssetPackData,
  ModClipCmd,
  ModPack,
  ModPictures,
  ModPlayerView,
  ModStorageDelta,
  ModTaggedPartInfo,
  ModWalkSnapshot,
  ShownDisplay,
  StagedFolderData,
} from '../../shared/mods/protocol';
import type { ModMusicCmd } from '../../worker/mod-runner';
import type { ModWorkerAsk, ModWorkerSays } from '../../worker/mod-worker';

export type StageOptionFolderFn = (modId: string, optionId: string) => Promise<StagedFolderData | null>;
export type LoadModStorageFn = (modId: string) => Promise<Record<string, Uint8Array>>;
export type FlushModStorageFn = (modId: string, deltas: readonly ModStorageDelta[]) => Promise<{ readonly ok: boolean; readonly reason?: string }>;

export interface StartModExtras {
  readonly stagedFolders?: Readonly<Record<string, StagedFolderData>>;
  readonly hideUnnamedSystems?: boolean;
  readonly stageOptionFolder?: StageOptionFolderFn;
  readonly loadModStorage?: LoadModStorageFn;
  readonly flushModStorageDeltas?: FlushModStorageFn;
}

export interface ModPort {
  readonly mod: ModPack;
  open(d: ShownDisplay): void;
  close(id: number): void;
  feed(ship: PreviewModShip, taggedParts?: readonly ModTaggedPartInfo[]): void;
  /** Copied for this mod. */
  hull(xyz: Float32Array): void;
  /** `eye`: the viewer's, in the ship's frame. Nothing while an answer is still out. */
  draw(now: number, eye: Vec3 | null, shipDraw?: boolean): void;
  /** API 1.2: sync active audio voice IDs from `ModAudio` for `osm_sound_playing`. */
  playingVoices?(voices: readonly number[]): void;
  /** API 1.2: update pre-staged sandboxed folder contents for `"folder"` options. */
  stagedFolders?(folders: Readonly<Record<string, StagedFolderData>>): void;
  /** API 1.2: update starmap unnamed-system privacy scrubbing toggle. */
  hideUnnamedSystems?(hide: boolean): void;
  /** API 1.3: forward static walk-geometry snapshot once per Preview run. */
  walkSnapshot?(snapshot: ModWalkSnapshot): void;
  /** API 1.3: forward live player pose/gaze view for `osm_player_view`. */
  playerView?(view: ModPlayerView): void;
  /** API 1.3: dispatch `OSM_EVENT_INTERACT (27)` or `OSM_EVENT_UI_CHOICE (28)`. */
  uiEvent?(kind: 27 | 28, actorId: number, value: number): void;
  /** API 1.3: notify worker once an archetype finished loading (or failed). */
  archetypeReady?(handle: number, ready: boolean): void;
  /** Ends the worker. Nothing is heard from then on. Again: nothing. */
  end(): void;
}

/** What a port hears. `stopped` once, and nothing after it: the worker failed, or gave no answer for ANSWER_MS. `why` is for the log. */
export interface ModHears {
  pictures(p: ModPictures): void;
  music?(cmds: readonly ModMusicCmd[]): void;
  actorAssets?(archetypes: readonly ModArchetypeCmd[], clips: readonly ModClipCmd[]): void;
  stopped(why: string): void;
}

/** Starts a mod with the player's choices for its options. Neither of `hears` is called before it returns. */
export type StartMod = (
  mod: ModPack,
  options: Readonly<Record<string, string>>,
  hears: ModHears,
  assetPacks?: readonly ModAssetPackData[],
  extras?: StartModExtras,
) => ModPort;

async function collectStagedFolders(
  mod: ModPack,
  extras?: StartModExtras,
): Promise<Readonly<Record<string, StagedFolderData>> | undefined> {
  const out: Record<string, StagedFolderData> = { ...(extras?.stagedFolders ?? {}) };
  const stageFn =
    extras?.stageOptionFolder ??
    (globalThis as { drydockMods?: { stageOptionFolder?: StageOptionFolderFn } }).drydockMods?.stageOptionFolder;
  if (typeof stageFn === 'function') {
    const missing = mod.manifest.options.filter(
      (o) => o.type === 'folder' && !Object.hasOwn(out, o.id),
    );
    await Promise.all(
      missing.map(async (opt) => {
        try {
          const data = await stageFn(mod.manifest.id, opt.id);
          if (data) out[opt.id] = data;
        } catch {
          // Leave folder un-staged if broker refuses or fails.
        }
      }),
    );
  }
  return Object.keys(out).length > 0 ? out : undefined;
}

/**
 * In a worker of its own. The module is compiled here first (WebAssembly.compile), since a compiled one goes to the worker whole; until it is, the others wait. The worker is made as in preview-link.ts:
 * `new Worker(new URL('../../worker/mod-worker.ts', import.meta.url), { type: 'module', name })`.
 */
export const startMod: StartMod = (mod, options, hears, assetPacks, extras) => {
  let worker: Worker | null = null;
  let started = false;
  let waiting = false;
  let over = false;
  let timer: ReturnType<typeof setTimeout> | null = null;

  const queuedOps: ({ type: 'open'; display: ShownDisplay } | { type: 'close'; id: number })[] = [];
  let queuedFeed: { ship: PreviewModShip; taggedParts?: readonly ModTaggedPartInfo[] } | null = null;
  let queuedHull: Float32Array | null = null;
  let queuedVoices: readonly number[] | null = null;
  let queuedFolders: Readonly<Record<string, StagedFolderData>> | null = null;
  let queuedHideUnnamed: boolean | null = null;
  let queuedWalkSnapshot: ModWalkSnapshot | null = null;
  let queuedPlayerView: ModPlayerView | null = null;
  const queuedUiEvents: { kind: 27 | 28; actorId: number; value: number }[] = [];
  const pendingDeltas: ModStorageDelta[] = [];

  const flushFn =
    extras?.flushModStorageDeltas ??
    (globalThis as { drydockMods?: { flushModStorageDeltas?: FlushModStorageFn } }).drydockMods?.flushModStorageDeltas;
  const flushDeltas = (deltas?: readonly ModStorageDelta[]): void => {
    if (deltas && deltas.length > 0) pendingDeltas.push(...deltas);
    if (pendingDeltas.length === 0 || typeof flushFn !== 'function') return;
    const batch = pendingDeltas.splice(0, pendingDeltas.length);
    void flushFn(mod.manifest.id, batch).catch((err) => {
      console.warn(`[mod-link] storage flush failed for ${mod.manifest.id}`, err);
    });
  };

  const clearTimer = (): void => {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
  };

  const end = (): void => {
    if (over) return;
    over = true;
    clearTimer();
    flushDeltas();
    queuedOps.length = 0;
    queuedFeed = null;
    queuedHull = null;
    queuedVoices = null;
    queuedFolders = null;
    queuedHideUnnamed = null;
    queuedWalkSnapshot = null;
    queuedPlayerView = null;
    queuedUiEvents.length = 0;
    if (worker) {
      worker.terminate();
      worker = null;
    }
  };

  const fail = (why: string): void => {
    if (over) return;
    end();
    hears.stopped(why);
  };

  const arm = (ms: number, why: string): void => {
    clearTimer();
    timer = setTimeout(() => fail(why), ms);
  };

  const send = (m: ModWorkerAsk, transfer?: Transferable[]): void => {
    if (!worker || over) return;
    if (transfer) worker.postMessage(m, transfer);
    else worker.postMessage(m);
  };

  const flush = (): void => {
    if (queuedHideUnnamed !== null) {
      const hide = queuedHideUnnamed;
      queuedHideUnnamed = null;
      send({ type: 'hideUnnamedSystems', hide });
    }
    if (queuedFolders !== null) {
      const folders = queuedFolders;
      queuedFolders = null;
      send({ type: 'stagedFolders', folders });
    }
    if (queuedVoices !== null) {
      const voices = queuedVoices;
      queuedVoices = null;
      send({ type: 'playingVoices', voices });
    }
    if (queuedWalkSnapshot !== null) {
      const snapshot = queuedWalkSnapshot;
      queuedWalkSnapshot = null;
      send({ type: 'walkSnapshot', snapshot });
    }
    if (queuedPlayerView !== null) {
      const view = queuedPlayerView;
      queuedPlayerView = null;
      send({ type: 'playerView', view });
    }
    if (queuedHull !== null) {
      const copy = queuedHull.slice();
      queuedHull = null;
      send({ type: 'hull', xyz: copy }, [copy.buffer]);
    }
    for (const op of queuedOps) send(op);
    queuedOps.length = 0;
    if (queuedFeed !== null) {
      const feed = queuedFeed;
      queuedFeed = null;
      send(feed.taggedParts !== undefined ? { type: 'feed', ship: feed.ship, taggedParts: feed.taggedParts } : { type: 'feed', ship: feed.ship });
    }
    for (const ev of queuedUiEvents) send({ type: 'uiEvent', ...ev });
    queuedUiEvents.length = 0;
  };

  const folderOptions = mod.manifest.options.some((o) => o.type === 'folder');
  const stagePromise = folderOptions || extras?.stagedFolders ? collectStagedFolders(mod, extras) : Promise.resolve(undefined);
  const loadStorageFn =
    extras?.loadModStorage ??
    (globalThis as { drydockMods?: { loadModStorage?: LoadModStorageFn } }).drydockMods?.loadModStorage;
  const storagePromise =
    mod.manifest.uses.includes('storage') && typeof loadStorageFn === 'function'
      ? loadStorageFn(mod.manifest.id).catch(() => undefined)
      : Promise.resolve(undefined);

  Promise.all([WebAssembly.compile(mod.bytes as BufferSource), stagePromise, storagePromise]).then(
    ([module, stagedFolders, storage]) => {
      if (over) return;
      try {
        worker = new Worker(new URL('../../worker/mod-worker.ts', import.meta.url), { type: 'module', name: `mod-${mod.manifest.id}` });
      } catch (e) {
        fail(e instanceof Error ? e.message : String(e));
        return;
      }
      worker.addEventListener('message', (e: MessageEvent<ModWorkerSays>) => {
        if (over) return;
        const msg = e.data;
        if (msg.type === 'started') {
          started = true;
          clearTimer();
          flush();
        } else if (msg.type === 'pictures') {
          waiting = false;
          clearTimer();
          if (msg.pictures.storageDeltas && msg.pictures.storageDeltas.length > 0) {
            flushDeltas(msg.pictures.storageDeltas);
          }
          hears.pictures(msg.pictures);
        } else if (msg.type === 'music') {
          hears.music?.(msg.cmds);
        } else if (msg.type === 'actorAssets') {
          hears.actorAssets?.(msg.archetypes, msg.clips);
        } else if (msg.type === 'storageDeltas') {
          flushDeltas(msg.deltas);
        } else {
          fail(msg.why);
        }
      });
      worker.addEventListener('error', (e) => fail(e.message || `${mod.manifest.id} worker failed`));
      worker.addEventListener('messageerror', () => fail(`${mod.manifest.id} message could not be read`));
      arm(START_MS, `${mod.manifest.id} did not start within ${START_MS} ms`);
      send({
        type: 'start',
        module,
        manifest: mod.manifest,
        options,
        ...(assetPacks && assetPacks.length > 0 ? { assetPacks } : {}),
        ...(mod.ownFiles ? { ownFiles: mod.ownFiles } : {}),
        ...(stagedFolders ? { stagedFolders } : {}),
        ...(extras?.hideUnnamedSystems !== undefined ? { hideUnnamedSystems: extras.hideUnnamedSystems } : {}),
        ...(storage ? { storage } : {}),
      });
    },
    (e: unknown) => {
      fail(e instanceof Error ? e.message : String(e));
    },
  );

  return {
    mod,
    open(display) {
      if (over) return;
      if (!started) queuedOps.push({ type: 'open', display });
      else send({ type: 'open', display });
    },
    close(id) {
      if (over) return;
      if (!started) queuedOps.push({ type: 'close', id });
      else send({ type: 'close', id });
    },
    feed(ship, taggedParts) {
      if (over) return;
      if (!started) queuedFeed = { ship, taggedParts };
      else send(taggedParts !== undefined ? { type: 'feed', ship, taggedParts } : { type: 'feed', ship });
    },
    hull(xyz) {
      if (over) return;
      const copy = xyz.slice();
      if (!started) queuedHull = copy;
      else send({ type: 'hull', xyz: copy }, [copy.buffer]);
    },
    draw(now, eye, shipDraw) {
      if (over || !started || waiting) return;
      waiting = true;
      arm(ANSWER_MS, `${mod.manifest.id} did not answer within ${ANSWER_MS} ms`);
      send(shipDraw !== undefined ? { type: 'draw', now, eye, shipDraw } : { type: 'draw', now, eye });
    },
    playingVoices(voices) {
      if (over) return;
      const copy = [...voices];
      if (!started) queuedVoices = copy;
      else send({ type: 'playingVoices', voices: copy });
    },
    stagedFolders(folders) {
      if (over) return;
      if (!started) queuedFolders = { ...(queuedFolders ?? {}), ...folders };
      else send({ type: 'stagedFolders', folders });
    },
    hideUnnamedSystems(hide) {
      if (over) return;
      if (!started) queuedHideUnnamed = hide;
      else send({ type: 'hideUnnamedSystems', hide });
    },
    walkSnapshot(snapshot) {
      if (over) return;
      if (!started) queuedWalkSnapshot = snapshot;
      else send({ type: 'walkSnapshot', snapshot });
    },
    playerView(view) {
      if (over) return;
      if (!started) queuedPlayerView = view;
      else send({ type: 'playerView', view });
    },
    uiEvent(kind, actorId, value) {
      if (over) return;
      if (!started) queuedUiEvents.push({ kind, actorId, value });
      else send({ type: 'uiEvent', kind, actorId, value });
    },
    archetypeReady(handle, ready) {
      if (over || !started) return;
      send({ type: 'archetypeReady', handle, ready });
    },
    end,
  };
};
