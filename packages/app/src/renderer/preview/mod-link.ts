// SPDX-License-Identifier: MIT
// A mod's thread as the page sees it: one that answers, or one that is ended.
import type { Vec3 } from '@drydock-soh/core/api';
import type { PreviewModShip } from '@drydock-soh/core-rs';
import { ANSWER_MS, START_MS } from '../../shared/mods/limits';
import type { ModAssetPackData, ModPack, ModPictures, ModTaggedPartInfo, ShownDisplay, StagedFolderData } from '../../shared/mods/protocol';
import type { ModMusicCmd } from '../../worker/mod-runner';
import type { ModWorkerAsk, ModWorkerSays } from '../../worker/mod-worker';

export type StageOptionFolderFn = (modId: string, optionId: string) => Promise<StagedFolderData | null>;

export interface StartModExtras {
  readonly stagedFolders?: Readonly<Record<string, StagedFolderData>>;
  readonly hideUnnamedSystems?: boolean;
  readonly stageOptionFolder?: StageOptionFolderFn;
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
  /** Ends the worker. Nothing is heard from then on. Again: nothing. */
  end(): void;
}

/** What a port hears. `stopped` once, and nothing after it: the worker failed, or gave no answer for ANSWER_MS. `why` is for the log. */
export interface ModHears {
  pictures(p: ModPictures): void;
  music?(cmds: readonly ModMusicCmd[]): void;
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
    queuedOps.length = 0;
    queuedFeed = null;
    queuedHull = null;
    queuedVoices = null;
    queuedFolders = null;
    queuedHideUnnamed = null;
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
  };

  const folderOptions = mod.manifest.options.some((o) => o.type === 'folder');
  const stagePromise = folderOptions || extras?.stagedFolders ? collectStagedFolders(mod, extras) : Promise.resolve(undefined);

  Promise.all([WebAssembly.compile(mod.bytes as BufferSource), stagePromise]).then(
    ([module, stagedFolders]) => {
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
          hears.pictures(msg.pictures);
        } else if (msg.type === 'music') {
          hears.music?.(msg.cmds);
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
    end,
  };
};
