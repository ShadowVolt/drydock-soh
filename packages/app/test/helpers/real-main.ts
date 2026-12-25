// SPDX-License-Identifier: MIT
// A tab joined end to end in one thread, over real files in a temporary folder: the page's DocumentSession, its document
// worker (loop-host.ts), and main's own handlers with a file guard, a recovery keeper and the trust record, as main.ts
// sets them up. For the tests of saving, reopening and recovery, where what is on disk is the point.
import { existsSync, mkdirSync } from 'node:fs';
import { mkdir, rm } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { FileGuard, watchTextures, writeFileAtomic, type FolderWatcher } from '../../src/main/file-guard';
import { createHandlers, type HandlerDeps, type Handlers } from '../../src/main/ipc-handlers';
import { RecoveryKeeper, type RecoverySnapshot } from '../../src/main/recovery';
import { RecoveryTrust } from '../../src/main/recovery-trust';
import { SettingsStore } from '../../src/main/settings';
import { asTab, asWin, TabModel, type TabId } from '../../src/main/tabs';
import { WindowRegistry } from '../../src/main/windows';
import { DocumentSession } from '../../src/renderer/document';
import { CompanionCopies } from '@drydock-soh/tools';
import { CHANNELS, type CompanionSave, type DocumentState, type OpenResult, type OutsideNews, type OutsideRead, type Question, type WriteResult } from '../../src/shared/ipc';
import { FakeBridge } from './bridge';
import { loopDoc, type LoopDoc } from './loop-host';

/** The page's bridge over main's handlers. What these tests don't use stays FakeBridge's. */
class RealBridge extends FakeBridge {
  /** Main's news of files other programs saved is lost. */
  quiet = false;
  constructor(private readonly h: () => Handlers, private readonly id: TabId, private readonly saveTo: () => string | null) {
    super();
  }
  override openPath(p: string): Promise<OpenResult> { return this.h().openPath(this.id, p); }
  override reread(): Promise<OpenResult> { return this.h().reread(this.id); }
  override opened(token: number, accepted: boolean): void { this.h().opened(this.id, token, accepted); }
  override cleared(): void { this.h().cleared(this.id); }
  override write(p: string, b: Uint8Array, o: boolean, c?: CompanionSave): Promise<WriteResult> { return this.h().write(this.id, p, b, o, structuredClone(c)); }
  override saveAsDialog(n: string, b: Uint8Array, c?: CompanionSave): Promise<WriteResult> { return this.h().saveAsDialog(this.id, n, b, structuredClone(c)); }
  override setDocumentState(s: DocumentState): void { super.setDocumentState(s); this.h().setDocumentState(this.id, s); }
  override textureSources(files: readonly string[]): Promise<Record<string, Uint8Array>> { return this.h().textureSources(this.id, [...files]); }
  override layersLoaded(files: readonly string[]): void { this.h().layersLoaded(this.id, [...files]); }
  override pickFont(): ReturnType<FakeBridge['pickFont']> { return this.h().pickFont(this.id) as ReturnType<FakeBridge['pickFont']>; }
  override readFonts(fonts: readonly { file: string; sha256: string }[] = []): Promise<{ sha256: string; bytes: Uint8Array }[]> { return this.h().readFonts(this.id, [...fonts]); }
  override watchTextures(files: readonly string[], known?: Readonly<Record<string, string>>): void { super.watchTextures(files); this.h().watchTextures(this.id, [...files], { ...known }); }
  override lookOutside(files: readonly string[]): Promise<OutsideNews[]> { return this.h().lookOutside(this.id, [...files]); }
  override outsideFile(file: string): Promise<OutsideRead> { return this.h().outsideFile(this.id, file); }
  override placeTexture(n: string, b: Uint8Array, rgba?: unknown, avoid?: readonly string[]): never { return this.h().placeTexture(this.id, n, b, rgba, avoid) as never; }
  override recoverNow(b: Uint8Array | null, t?: string | null, l?: never): void { super.recoverNow(b, t, l); void this.h().recoverNow(this.id, b, t, l); }
  override dropRecovery(): void { super.dropRecovery(); void this.h().dropRecovery(this.id); }
  /** The path the next Save As picks. */
  get target(): string | null { return this.saveTo(); }
}

export interface Tab {
  id: TabId;
  s: DocumentSession;
  doc: LoopDoc;
  bridge: RealBridge;
  keeper: RecoveryKeeper;
  /** Every message the page said, in order. */
  said: string[];
  /** Every notice main sent the page (the recovery keeper's). */
  notices: string[];
}

export interface RealMain {
  h: Handlers;
  trust: RecoveryTrust;
  /** The paths the next Save As dialogs pick. */
  saveAs: string[];
  /** The user's answers to main's own questions (a close), in order; with none left, Cancel. `asked` is every one asked. */
  answers: number[];
  asked: string[];
  /** Says that a file in a watched folder may have changed (every one with no name), as the system does; nothing is heard on its own unless `realWatch`. */
  heard(name?: string): void;
  /** The folders watched now. */
  watched(): string[];
  /** A new tab, with `file` read as its start file as every open is; `answers` are the user's to the questions that asks. */
  tab(file?: string, answers?: number[]): Promise<Tab>;
}

/** Main as it starts on `dir` (the project) with its settings under `settings`: call it again for a Drydock started anew. */
export function realMain(dir: string, settings: string, o: { beforeWrite?: (path: string) => void | Promise<void>; realWatch?: boolean; copies?: boolean; fileTimes?: HandlerDeps['fileTimes'] } = {}): RealMain {
  mkdirSync(dir, { recursive: true });
  mkdirSync(settings, { recursive: true });
  const store = new SettingsStore(settings);
  store.update({ lastProject: dir });
  const recoveryDir = join(settings, 'recovery');
  const trust = new RecoveryTrust(join(settings, 'recovery-trust.json'));
  const tabs = new TabModel();
  const saveAs: string[] = [];
  const answers: number[] = [];
  const asked: string[] = [];
  const sessions = new Map<TabId, DocumentSession>();
  const ask = async (_w: unknown, q: Question): Promise<number> => (asked.push(q.message), answers.shift() ?? q.cancelId);
  // The page's answer to main's save request, as app.ts gives it.
  const send = (id: TabId, channel: string, ...m: unknown[]): void => {
    if (channel === CHANNELS.outside && !bridges.get(id)?.quiet) for (const fn of [...(bridges.get(id)?.outsideFns ?? [])]) fn(m[0] as OutsideNews);
    if (channel === CHANNELS.saveRequest) void sessions.get(id)!.save().then((ok) => h.saveDone(id, m[0], ok), () => h.saveDone(id, m[0], false));
  };
  const keepers = new Map<TabId, RecoveryKeeper>();
  const docs = new Map<TabId, LoopDoc>();
  const notices = new Map<TabId, string[]>();
  const claims = new Set<string>();
  const bridges = new Map<TabId, RealBridge>();
  const watches = new Set<{ folder: string; hear(name?: string): void }>();
  const byHand: FolderWatcher = (folder, wanted, onEvent) => {
    const w = { folder, hear: (name?: string) => (name === undefined ? onEvent(null) : wanted(name) && onEvent(new Set([name.toLowerCase()]))) };
    watches.add(w);
    return () => void watches.delete(w);
  };
  const h = createHandlers({
    settings: store, registry: new WindowRegistry(), tabs, platform: process.platform, documentsDir: () => dir, recoveryDir, recoveryTrust: trust,
    newGuard: () => new FileGuard({ watch: () => () => undefined }),
    watchFolder: o.realWatch ? watchTextures : byHand,
    ...(o.copies ? { copies: new CompanionCopies(join(settings, 'companions')) } : {}),
    ...(o.fileTimes ? { fileTimes: o.fileTimes } : {}),
    dialogs: { open: async () => null, openFolder: async () => null, saveAs: async () => saveAs.shift() ?? null, ask },
    windows: { create: () => asWin(1), openTab: () => asTab(99), focusTab: () => undefined, closeTab: () => undefined, setTitle: () => undefined, send },
    saveText: (id, written) => docs.get(id)!.server.saveText(structuredClone(written)),
    keeper: (id) => {
      const k = new RecoveryKeeper({
        claims, fallbackDir: recoveryDir, trust,
        snapshot: () => new Promise<RecoverySnapshot>((done) => docs.get(id)!.server.snapshot(done)),
        write: async (p, bytes) => {
          await o.beforeWrite?.(p);
          if (resolve(dirname(p)) === resolve(recoveryDir)) await mkdir(recoveryDir, { recursive: true });
          await writeFileAtomic(p, bytes);
        },
        remove: (p) => rm(p, { force: true }),
        exists: (p) => existsSync(p),
        say: (t) => notices.get(id)!.push(t),
      });
      keepers.set(id, k);
      return k;
    },
  });
  tabs.addWindow(asWin(1));
  h.addWindow(asWin(1), { from: null });
  let n = 0;
  return {
    h, trust, saveAs, answers, asked,
    heard: (name) => void [...watches].forEach((w) => w.hear(name)),
    watched: () => [...watches].map((w) => w.folder),
    async tab(file, pageAnswers = []) {
      const id = asTab(++n);
      tabs.addTab(asWin(1), id);
      const doc = loopDoc();
      docs.set(id, doc);
      notices.set(id, []);
      h.addTab(id, asWin(1), file ?? null);
      const bridge = new RealBridge(() => h, id, () => saveAs[0] ?? null);
      bridges.set(id, bridge);
      const s = await DocumentSession.start(bridge, doc);
      sessions.set(id, s);
      const said: string[] = [];
      s.onMessage((m) => void said.push(m));
      bridge.answers.push(...pageAnswers);
      const first = await h.initialFile(id);
      if (first) await s.openInitial(first);
      return { id, s, doc, bridge, keeper: keepers.get(id)!, said, notices: notices.get(id)! };
    },
  };
}
