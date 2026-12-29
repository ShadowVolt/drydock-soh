// SPDX-License-Identifier: MIT
// The page's bridge to main, over in-memory files: scripted answers to ask(), a recorded setDocumentState, writes that
// can be held or refused, and the recovery copies the page asked for. The document channel (docPost, onDoc, onDocLost)
// does nothing here: the tests give the session a loopDoc() instead.
import { noGuide } from './guide-bridge';
import { DEFAULT_SETTINGS, type ClipData, type CompanionSave, type DiskEvent, type DocumentState, type DrydockBridge, type FetchedPicture, type LibraryRead, type OpenResult, type OutsideNews, type OutsideRead, type PageReady, type Question, type Settings, type WriteResult } from '../../src/shared/ipc';

const NO_COMPANION: CompanionSave = { text: null, overExisting: '{}', unreadable: false };

export class FakeBridge implements DrydockBridge {
  guide = noGuide();
  testHooks = false;
  files = new Map<string, Uint8Array>();
  answers: number[] = [];
  questions: Question[] = [];
  states: DocumentState[] = [];
  writes: { path: string; bytes: Uint8Array; overwrite: boolean }[] = [];
  nextWrite: WriteResult | null = null;
  gate: Promise<void> | null = null;
  /** Holds the first question open until released. */
  askGate: Promise<void> | null = null;
  /** Holds the Save As dialog open until released. */
  saveAsGate: Promise<void> | null = null;
  dialogOpen: OpenResult = { ok: false, cancelled: true };
  saveAsResult: WriteResult = { ok: true, path: 'new.SoH', notes: [] };
  saveAsCalls: { name: string; bytes: Uint8Array }[] = [];
  diskFns = new Set<(e: DiskEvent) => void>();
  initial: OpenResult | null = null;
  /** What recoverNow was given, in order: the bytes, and the companion text beside them. */
  recovered: (Uint8Array | null)[] = [];
  recoveredCompanions: (string | null | undefined)[] = [];
  /** The third argument of each recoverNow: whether the companion text left something out. */
  recoveredLeftOut: (readonly string[] | undefined)[] = [];
  /** How many times the page asked main to remove the recovery copy it was offered. */
  droppedRecovery = 0;
  /** The next openDialog result, once; dialogOpen after it. */
  nextOpen: OpenResult | null = null;
  /** Recovery copies offered with the next read of a path: its bytes and companion text. */
  private offers = new Map<string, { bytes: Uint8Array; companionText?: string; older?: boolean; others?: string[] }>();
  /** Each read main hands out carries a token; the page answers with opened(token, accepted). */
  private tokens = 0;
  settled: { token: number; accepted: boolean }[] = [];
  /** The next openPath result is handed out only once this is released. */
  readGate: Promise<void> | null = null;
  clears = 0;
  /** The companion each write or save-as was given, last one. */
  lastWriteCompanion: CompanionSave | null = null;
  /** The companion files, by the design's path: what a write put there, and what an open reads. */
  private companions = new Map<string, string>();
  private unread = new Map<string, string>();
  private releaseHeld: (() => void) | null = null;

  /** The text of the companion file the last writes left beside `path`, or null when there is none. */
  companionWritten(path: string): string | null {
    return this.companions.get(path) ?? null;
  }
  /** A companion file already beside `path`, as a user's earlier session left it. */
  companionFile(path: string, text: string): void {
    this.companions.set(path, text);
  }
  /** The companion file beside `path` can't be read when the design is opened: the system's `reason`. */
  companionUnread(path: string, reason: string): void {
    this.unread.set(path, reason);
  }
  private keepCompanion(path: string, c: CompanionSave): void {
    this.lastWriteCompanion = c;
    if (!c.unreadable && c.text !== null) this.companions.set(path, c.text);
  }

  /** The next read of `path` carries a newer recovery copy holding `bytes` (and `companionText` beside it), saved at time 0. */
  offerRecovery(path: string, bytes: Uint8Array, companionText?: string, older?: boolean, others?: string[]): void {
    this.offers.set(path, { bytes, ...(companionText === undefined ? {} : { companionText }), ...(older ? { older } : {}), ...(others ? { others } : {}) });
  }

  /** The next write is refused with `message`, as main words a failed save. */
  failNextWrite(message: string): void {
    this.nextWrite = { ok: false, cancelled: false, message };
  }
  /** The next write waits until releaseWrite(). */
  holdNextWrite(): void {
    this.gate = new Promise<void>((r) => {
      this.releaseHeld = () => {
        this.gate = null;
        r();
      };
    });
  }
  releaseWrite(): void {
    const r = this.releaseHeld;
    this.releaseHeld = null;
    r?.();
  }

  async initialFile() { return this.initial; }
  async openDialog() {
    const r = this.nextOpen;
    this.nextOpen = null;
    return r ?? this.dialogOpen;
  }
  /** Paths main opens in another tab (or shows the tab that has them): openPath answers elsewhere for these. */
  elsewhere = new Set<string>();
  async openPath(path: string): Promise<OpenResult> {
    if (this.elsewhere.has(path)) return { ok: false, cancelled: true, elsewhere: true };
    const bytes = this.files.get(path);
    if (this.readGate) { const g = this.readGate; this.readGate = null; await g; }
    const reason = this.unread.get(path);
    const offer = this.offers.get(path);
    this.offers.delete(path);
    return bytes
      ? {
          ok: true, path, bytes, token: ++this.tokens, companionText: reason === undefined ? (this.companions.get(path) ?? null) : null,
          ...(reason === undefined ? {} : { companionUnread: reason }),
          ...(offer ? { recovery: { bytes: offer.bytes, savedAt: 0, ...(offer.companionText === undefined ? {} : { companionText: offer.companionText }), ...(offer.older ? { older: true } : {}), ...(offer.others ? { others: offer.others } : {}) } } : {}),
        }
      : { ok: false, cancelled: false, message: `no ${path}` };
  }
  async openFolderDialog() { return null; }
  async project() { return null; }
  async write(path: string, bytes: Uint8Array, overwrite: boolean, companion: CompanionSave = NO_COMPANION): Promise<WriteResult> {
    this.writes.push({ path, bytes, overwrite });
    if (this.gate) await this.gate;
    if (this.nextWrite) { const r = this.nextWrite; this.nextWrite = null; return r; }
    this.files.set(path, bytes);
    this.keepCompanion(path, companion);
    return { ok: true, path, notes: [] };
  }
  async saveAsDialog(name: string, bytes: Uint8Array, companion: CompanionSave = NO_COMPANION): Promise<WriteResult> {
    this.saveAsCalls.push({ name, bytes });
    if (this.saveAsGate) await this.saveAsGate;
    if (this.saveAsResult.ok) {
      this.files.set(this.saveAsResult.path, bytes);
      this.keepCompanion(this.saveAsResult.path, companion);
    }
    return this.saveAsResult;
  }
  async reread(): Promise<OpenResult> { return { ok: true, path: 'a.SoH', bytes: this.files.get('a.SoH')!, token: ++this.tokens, companionText: this.companions.get('a.SoH') ?? null }; }
  opened(token: number, accepted: boolean) { this.settled.push({ token, accepted }); }
  cleared() { this.clears += 1; }
  openInNewWindow() {}
  setDocumentState(s: DocumentState) { this.states.push(s); }
  setModelState() {}
  previewHasKeys() {}
  async ask(q: Question) {
    this.questions.push(q);
    const answer = this.answers.shift() ?? q.cancelId;
    const gate = this.askGate;
    this.askGate = null;
    if (gate) await gate;
    return answer;
  }
  mainAction() {}
  openPreferences() {}
  async settings(): Promise<Settings> { return DEFAULT_SETTINGS; }
  async setUnits() {}
  async updateSettings(): Promise<Settings> { return DEFAULT_SETTINGS; }
  onSettings() { return () => {}; }
  onDisk(fn: (e: DiskEvent) => void) { this.diskFns.add(fn); return () => this.diskFns.delete(fn); }
  onCommand() { return () => {}; }
  onSaveRequest() { return () => {}; }
  saveDone() {}
  onStatus() { return () => {}; }
  onShown() { return () => {}; }
  /** What the page said it opened as it started, in order. */
  ready: PageReady[] = [];
  pageReady(r: PageReady) { this.ready.push(r); }
  onProjectChanged() { return () => {}; }
  docPost() {}
  onDoc() { return () => {}; }
  onDocLost() { return () => {}; }
  recoverNow(bytes: Uint8Array | null, companionText?: string | null, leftOut?: readonly string[]) { this.recovered.push(bytes); this.recoveredCompanions.push(companionText); this.recoveredLeftOut.push(leftOut); }
  dropRecovery() { this.droppedRecovery += 1; }
  async openRecovered(name: string): Promise<OpenResult> { return { ok: false, cancelled: false, message: `no ${name}` }; }
  async discardRecovered(): Promise<string | null> { return null; }
  async keptCopies(): Promise<string[]> { return []; }
  async notesCopies(): Promise<[]> { return []; }
  async readNotes(): Promise<string | null> { return null; }
  async skyPlace(): Promise<number> { return 104; }
  async mods() { return { mods: [], left: [] }; }
  onNotice() { return () => {}; }
  onClaudeFile() { return () => {}; }
  claudeFileDone() {}
  /** The reference pictures the page kept, by their path from the design's folder. */
  pictures = new Map<string, Uint8Array>();
  /** The next pickReferenceImage answer. */
  nextPicture: { ok: true; name: string; bytes: Uint8Array } | { ok: false; reason: string } = { ok: false, reason: 'cancelled' };
  async pickReferenceImage() {
    return this.nextPicture;
  }
  async pickTargetShip(): Promise<{ ok: false; reason: string }> {
    return { ok: false, reason: 'cancelled' };
  }
  async pickKitLibrary(): Promise<{ ok: false; reason: string }> {
    return { ok: false, reason: 'cancelled' };
  }
  /** The next pickModelFile answer. */
  nextModel: Awaited<ReturnType<DrydockBridge['pickModelFile']>> = { ok: false, reason: 'cancelled' };
  async pickModelFile() {
    return this.nextModel;
  }
  /** The files saveExport was given, by name; `nextExport` answers it when set. */
  exported = new Map<string, Uint8Array>();
  nextExport: Awaited<ReturnType<DrydockBridge['saveExport']>> | null = null;
  async saveExport(name: string, bytes: Uint8Array): Promise<Awaited<ReturnType<DrydockBridge['saveExport']>>> {
    if (this.nextExport) return this.nextExport;
    this.exported.set(name, bytes);
    return { ok: true, name };
  }
  /** The images saveImage was given, by name; `nextImage` answers it when set. */
  images = new Map<string, Uint8Array>();
  nextImage: Awaited<ReturnType<DrydockBridge['saveImage']>> | null = null;
  async saveImage(name: string, png: Uint8Array): Promise<Awaited<ReturnType<DrydockBridge['saveImage']>>> {
    if (this.nextImage) return this.nextImage;
    this.images.set(name, png);
    return { ok: true, name };
  }
  async storeReference(name: string, png: Uint8Array): Promise<{ ok: true; file: string }> {
    const file = `references/${name}`;
    this.pictures.set(file, png);
    return { ok: true, file };
  }
  async readReference(file: string): Promise<{ ok: true; bytes: Uint8Array } | { ok: false; reason: string }> {
    const bytes = this.pictures.get(file);
    return bytes ? { ok: true, bytes } : { ok: false, reason: `The picture ${file} is missing.` };
  }
  /** A texture kept as texture:place keeps it, in `pictures` under its path ('textures/plates.png'). */
  /** The texture sources the page read: none are on disk here. */
  readonly sourceReads: string[][] = [];
  async textureSources(files: readonly string[]): Promise<Record<string, Uint8Array>> {
    this.sourceReads.push([...files]);
    return {};
  }
  async pickFont(): Promise<{ ok: false; reason: string }> {
    return { ok: false, reason: 'cancelled' };
  }
  async readFonts(): Promise<{ sha256: string; bytes: Uint8Array }[]> {
    return [];
  }
  layersLoaded(_files: readonly string[]): void {}
  /** The lists of texture files the page asked main to watch, in order. */
  readonly watched: string[][] = [];
  watchTextures(files: readonly string[], _known?: Readonly<Record<string, string>>): void { this.watched.push([...files]); }
  readonly outsideFns = new Set<(n: OutsideNews) => void>();
  onOutside(fn: (n: OutsideNews) => void) { this.outsideFns.add(fn); return () => void this.outsideFns.delete(fn); }
  async lookOutside(_files: readonly string[]): Promise<OutsideNews[]> { return []; }
  async outsideFile(_file: string): Promise<OutsideRead> { return { ok: false, what: 'gone' }; }
  async clipboardImage(): Promise<Uint8Array | null> {
    return null;
  }
  async placeTexture(name: string, bytes: Uint8Array): Promise<{ ok: true; file: string; created: string[] }> {
    const file = `textures/${name}`;
    this.pictures.set(file, bytes);
    return { ok: true, file, created: [file] };
  }
  keepPlacedTexture(): void {}
  async unplaceTexture(files: readonly string[]): Promise<string[]> {
    for (const f of files) this.pictures.delete(f);
    return [...files];
  }
  /** The next fetchReferenceLinks answer, and the links asked for. */
  nextLinks: FetchedPicture[] = [];
  linksAsked: string[][] = [];
  async fetchReferenceLinks(urls: string[]): Promise<FetchedPicture[]> {
    this.linksAsked.push(urls);
    return this.nextLinks;
  }
  onAskLinks() { return () => {}; }
  linksChosen() {}
  onClaudePictures() { return () => {}; }
  claudePicturesDone() {}
  clip: ClipData | null = null;
  async clipCopy(c: ClipData): Promise<boolean> {
    this.clip = c;
    return true;
  }
  async clipPaste(): Promise<ClipData | null> {
    return this.clip;
  }
  async clipHeld(): Promise<boolean> {
    return this.clip !== null;
  }
  onClip() { return () => {}; }
  /** The next readLibrary answer, and the refs it was asked for. */
  nextLibrary: LibraryRead = { ok: false, reason: 'none' };
  libraryReads: (string | null)[] = [];
  async readLibrary(ref: string | null): Promise<LibraryRead> {
    this.libraryReads.push(ref);
    return this.nextLibrary;
  }
  async createLibrary(): Promise<{ ok: false; reason: string }> {
    return { ok: false, reason: 'cancelled' };
  }
  async openLibrary(): Promise<{ ok: false; reason: string }> {
    return { ok: false, reason: 'none' };
  }
  async relocateLibrary(): Promise<{ ok: false; reason: string }> {
    return { ok: false, reason: 'cancelled' };
  }
  async sendRoom(): Promise<{ ok: false; reason: string }> {
    return { ok: false, reason: 'cancelled' };
  }
  async takeSentRoom(): Promise<null> {
    return null;
  }
  roomTaken(): void {}
  onRoomSent() { return () => undefined; }
  librarySavedFns = new Set<(id: string) => void>();
  onLibrarySaved(fn: (id: string) => void) { this.librarySavedFns.add(fn); return () => this.librarySavedFns.delete(fn); }
  fireDisk(e: DiskEvent) { for (const f of this.diskFns) f(e); }
  // Finalize's copy and the game library (Systems S1 Task 7): nothing written, no hook.
  async writeFinalCopy(): Promise<{ ok: false; text: string }> {
    return { ok: false, text: 'no final copy here' };
  }
  async finalCopyOf(): Promise<string | null> {
    return null;
  }
  async libraryStatus(): Promise<{ status: { kind: 'unavailable'; text: string }; text: string }> {
    return { status: { kind: 'unavailable', text: 'no hook here' }, text: 'no hook here' };
  }
  libraryWant(): void {}
  onLibraryStatus() { return () => undefined; }
  onLibrarySaid() { return () => undefined; }
  async libraryPreview(): Promise<{ error: string }> {
    return { error: 'no hook here' };
  }
  async libraryFolder(): Promise<{ ready: boolean; text: string | null }> {
    return { ready: true, text: null };
  }
  async librarySave(): Promise<{ kind: 'refused'; text: string; lines: string[] }> {
    return { kind: 'refused', text: 'no hook here', lines: [] };
  }
  async libraryList(): Promise<{ designs: never[]; text: string; nextIsRefresh: boolean }> {
    return { designs: [], text: 'no hook here', nextIsRefresh: false };
  }
  async libraryOpen(): Promise<{ kind: 'refused'; text: string; lines: string[] }> {
    return { kind: 'refused', text: 'no hook here', lines: [] };
  }
  async libraryMediaSave(): Promise<{ kind: 'refused'; text: string; lines: string[] }> {
    return { kind: 'refused', text: 'no hook here', lines: [] };
  }
  async libraryCancel(): Promise<string> {
    return '';
  }
  onLibraryListed() {
    return () => undefined;
  }
}
