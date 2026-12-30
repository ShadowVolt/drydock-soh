// SPDX-License-Identifier: MIT
// A mod's thread in Preview: a worker for each mod (renderer/preview/mod-link.ts starts and ends it; shared/mods/protocol.ts has what goes between).
// A mod that never returns stops only this thread, and the page ends it.
// Like Preview's own worker it has to be a file of the build.
import type { ModAsk, ModSays, StagedFolderData } from '../shared/mods/protocol';
import { arraysOf, ModRunner, type ModMusicCmd } from './mod-runner';

export type ModWorkerAsk =
  | (Extract<ModAsk, { type: 'start' }> & {
      readonly stagedFolders?: Readonly<Record<string, StagedFolderData>>;
      readonly hideUnnamedSystems?: boolean;
    })
  | Exclude<ModAsk, { type: 'start' }>
  | { readonly type: 'stagedFolders'; readonly folders: Readonly<Record<string, StagedFolderData>> }
  | { readonly type: 'hideUnnamedSystems'; readonly hide: boolean }
  | { readonly type: 'playingVoices'; readonly voices: readonly number[] };

export type ModWorkerSays = ModSays | { readonly type: 'music'; readonly cmds: readonly ModMusicCmd[] };

/** The worker's own global, which the page's types don't have. */
const thread = globalThis as unknown as {
  postMessage(m: ModWorkerSays, transfer: readonly ArrayBuffer[]): void;
  addEventListener(type: 'message', fn: (e: MessageEvent<ModWorkerAsk>) => void): void;
};

let runner: ModRunner | null = null;
let stopped = false;

function flushMusic(): void {
  if (runner === null) return;
  const cmds = runner.drainMusic();
  if (cmds.length > 0) thread.postMessage({ type: 'music', cmds }, []);
}

function flushStorage(): void {
  if (runner === null) return;
  const deltas = runner.drainStorageDeltas();
  if (deltas.length === 0) return;
  const transfer = deltas.flatMap((d) => (d.op === 'set' && d.data.buffer instanceof ArrayBuffer ? [d.data.buffer] : []));
  thread.postMessage({ type: 'storageDeltas', deltas }, transfer);
}

function flushActorAssets(): void {
  if (runner === null) return;
  const { archetypes, clips } = runner.drainActorAssets();
  if (archetypes.length === 0 && clips.length === 0) return;
  const transfer = new Set<ArrayBuffer>();
  for (const a of archetypes) {
    if (a.op === 'createRig') {
      if (a.osmmBytes.buffer instanceof ArrayBuffer) transfer.add(a.osmmBytes.buffer);
      if (a.textureBytes?.buffer instanceof ArrayBuffer) transfer.add(a.textureBytes.buffer);
    } else if (a.op === 'createSpecies') {
      if (a.outfitTexBytes?.buffer instanceof ArrayBuffer) transfer.add(a.outfitTexBytes.buffer);
      if (a.outfitMaskBytes?.buffer instanceof ArrayBuffer) transfer.add(a.outfitMaskBytes.buffer);
    }
  }
  for (const c of clips) {
    if (c.bytes.buffer instanceof ArrayBuffer) transfer.add(c.bytes.buffer);
  }
  thread.postMessage({ type: 'actorAssets', archetypes, clips }, [...transfer]);
}

function heard(m: ModWorkerAsk): void {
  if (m.type === 'start') {
    runner = new ModRunner(
      m.module,
      m.manifest,
      m.options,
      m.assetPacks,
      m.ownFiles,
      m.stagedFolders,
      m.hideUnnamedSystems,
      m.storage,
    );
    thread.postMessage({ type: 'started' }, []);
    flushMusic();
    flushActorAssets();
    flushStorage();
    return;
  }
  if (runner === null) throw new Error('the mod was not started');
  if (m.type === 'open') {
    runner.open(m.display);
    flushActorAssets();
    flushStorage();
  } else if (m.type === 'close') {
    runner.close(m.id);
    flushActorAssets();
    flushStorage();
  } else if (m.type === 'feed') {
    runner.feed(m.ship, m.taggedParts);
    flushMusic();
    flushActorAssets();
    flushStorage();
  } else if (m.type === 'hull') {
    runner.hull(m.xyz);
    flushStorage();
  } else if (m.type === 'stagedFolders') {
    runner.setStagedFolders(m.folders);
    flushStorage();
  } else if (m.type === 'hideUnnamedSystems') {
    runner.setHideUnnamedSystems(m.hide);
    flushStorage();
  } else if (m.type === 'playingVoices') {
    runner.setPlayingVoices(m.voices);
    flushStorage();
  } else if (m.type === 'walkSnapshot') {
    runner.setWalkSnapshot(m.snapshot);
    flushStorage();
  } else if (m.type === 'playerView') {
    runner.setPlayerView(m.view);
    flushStorage();
  } else if (m.type === 'archetypeReady') {
    runner.setArchetypeReady(m.handle, m.ready);
    flushStorage();
  } else if (m.type === 'uiEvent') {
    runner.uiEvent(m.kind, m.actorId, m.value);
    flushActorAssets();
    flushStorage();
  } else {
    const pictures = runner.draw(m.now, m.eye, m.shipDraw);
    thread.postMessage({ type: 'pictures', pictures }, arraysOf(pictures));
    flushMusic();
    flushStorage();
  }
}

thread.addEventListener('message', ({ data }) => {
  if (stopped) return;
  try {
    heard(data);
  } catch (e) {
    stopped = true;
    thread.postMessage({ type: 'stopped', why: e instanceof Error ? e.message : String(e) }, []);
  }
});
