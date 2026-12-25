// SPDX-License-Identifier: MIT
// Texture files other programs save while the design is open, on the page's side (Surface C Task 18A). Main watches the
// files the design names (main/outside-files.ts) and says when one changed; this asks for its bytes when nothing else of
// the session is under way and gives them to the document worker, where core loads them as one undo step or says what
// stands in the way (core host/outside.ts). What the user has to answer is kept here as a list; nothing waits for an
// answer. The session (document.ts) holds one of these and runs it in its queue, so no file comes in during a save or an
// open, and a save looks at the files first. A source file that changed while the design was closed comes in by the same
// way once the design is open, told by the hash the list has for it, or, in a list without one, by the picture the slot
// shows where that settles it and the file was saved after the design, else the ship keeps its picture, with a note. So it
// does where another program has saved the design since Drydock did, as its picture may be the newer one. Nothing is asked
// about one then, as the design only opened.
import * as api from '@drydock-soh/core/api';
import type { DrydockBridge, OutsideNews, OutsideRead } from '../shared/ipc';
import { TEXT } from '../shared/text';
import type { MessageKind } from './status-message';
import type { DocumentHost } from './worker-host';

/**
 * A texture file another program changed, waiting for the user: `layer` null for the texture's own source file. 'conflict':
 * both sides changed, or `because` loading it would drop the steps waiting to be redone, an earlier load of it was undone,
 * a save has put the layer in another file since, it isn't known which part of the file a piece shows, or another program
 * has put a picture in the ship since the last save ('ship'). 'size': a layer's picture of another `size`.
 */
export interface OutsideEdit {
  readonly texture: string;
  readonly layer: string | null;
  readonly file: string;
  readonly why: 'conflict' | 'size' | 'unreadable' | 'gone';
  readonly size?: readonly [number, number];
  readonly because?: 'redo' | 'undone' | 'moved' | 'part' | 'ship';
  /** With 'size': the layer has changed in Drydock too. */
  readonly mine?: true;
  /** There are steps to redo now, which an answer that loads the file drops. */
  readonly dropsRedo?: true;
  /** With 'unreadable': why, as the end of a sentence about the file. */
  readonly reason?: string;
}
export type OutsideAnswer = 'use' | 'keep' | 'resample';

/** Where a file is used: a texture and one of its layers, or the texture itself (null). */
interface Use {
  readonly texture: string;
  readonly layer: string | null;
}
/** The layer a file was saved away from: its painted mask, or its own pixels. */
interface Former extends Use {
  readonly mask: boolean;
}
/** What a question is judged against: the layer's pixels or the texture's place, whether there were steps to redo, and the worker's mark of the state. */
interface Stand {
  pixels: object | undefined;
  place: string;
  redo: boolean;
  mark: string;
}
/** A question as it is kept. `idle`: about a source file its texture shows nowhere now, so it isn't asked until that changes. */
type Item = OutsideEdit & { readonly idle?: true };
type Surface = NonNullable<api.Companion['surface']>;

const keyOf = (u: Use, file: string): string => [u.texture, u.layer ?? '', file].join('\n');
const fileName = (file: string): string => file.split('/').pop() ?? file;

/** The layers and textures of `c` whose picture is file `file` on disk. */
function usesOf(c: api.Companion, file: string): Use[] {
  const s = c.surface;
  if (!s) return [];
  const out: Use[] = [];
  for (const t of s.textures) {
    if ('file' in t.source && t.source.file === file && !(s.unsaved && Object.hasOwn(s.unsaved, file))) out.push({ texture: t.id, layer: null });
    for (const l of layersOf(s, t)) if (l.file === file || (l.mask && 'file' in l.mask && l.mask.file === file)) out.push({ texture: t.id, layer: l.id });
  }
  return out;
}
function layersOf(s: Surface, t: Surface['textures'][number]): readonly api.PaintLayer[] {
  const stack = 'stack' in t.source ? s.stacks?.[t.source.stack] : undefined;
  return stack && !stack.unknown ? stack.layers : [];
}

/** The files `c`'s textures come from, but for those only the design holds so far, each with the hash the list has for it, or null. */
function sourcesOf(c: api.Companion): Map<string, string | null> {
  const out = new Map<string, string | null>();
  for (const t of c.surface?.textures ?? []) {
    if (!('file' in t.source) || (c.surface!.unsaved && Object.hasOwn(c.surface!.unsaved, t.source.file))) continue;
    const { file } = t.source;
    out.set(file, out.get(file) ?? (t.sourceHash?.file === file ? t.sourceHash.sha256 : null));
  }
  return out;
}

/** Whether an answer to `e` loads the file, and so drops the steps waiting to be redone, without its own words saying so. */
const loads = (e: OutsideEdit): boolean => (e.why === 'conflict' && e.because !== 'redo') || e.why === 'size';

/** The words for `e` in design `c`, and the answers it takes with their labels. */
export function outsideWords(e: OutsideEdit, c: api.Companion): { text: string; answers: { id: OutsideAnswer; label: string }[] } {
  const t = TEXT.surface.paint.outside;
  const tex = c.surface?.textures.find((x) => x.id === e.texture);
  const layer = tex && c.surface && e.layer !== null ? layersOf(c.surface, tex).find((l) => l.id === e.layer) : undefined;
  const texture = tex?.name ?? e.texture;
  const what = e.layer === null ? texture : t.layer(layer?.name ?? e.layer, texture);
  const keep = { id: 'keep' as const, label: t.keep }, use = { id: 'use' as const, label: t.use };
  const redo = e.dropsRedo && loads(e) ? t.dropsRedo : '';
  switch (e.why) {
    case 'conflict':
      return {
        text: (e.because === 'redo' ? t.redo(e.file, what) : e.because === 'part' ? t.part(e.file, texture) : e.because === 'ship' ? t.ship(e.file, texture) : e.because === 'moved' ? t.moved(e.file, what, layer?.file ?? texture) : e.because === 'undone' ? t.undone(e.file, what) : t.conflict(e.file, what)) + redo,
        answers: [use, keep],
      };
    case 'size': {
      const stack = tex && 'stack' in tex.source ? c.surface?.stacks?.[tex.source.stack] : undefined;
      return { text: t.size(e.file, t.px(...(e.size ?? [0, 0])), what, t.px(...(stack?.size ?? [0, 0])), e.mine === true, layer !== undefined && (layer.file === e.file || (layer.mask !== undefined && 'file' in layer.mask && layer.mask.file === e.file))) + redo, answers: [{ id: 'resample', label: t.resample }, keep] };
    }
    case 'unreadable':
      return { text: t.unreadable(e.file, e.reason ?? t.why.notWhole, what), answers: [{ id: 'use', label: t.again }, { id: 'keep', label: t.dismiss }] };
    case 'gone':
      return { text: e.layer === null ? t.goneSource(e.file, texture) : t.goneLayer(e.file, what), answers: [{ id: 'keep', label: t.dismiss }] };
  }
}

/** Waits for the session's answer to an outside edit (DocumentSession.answerOutsideEdit) and says what went wrong, if anything did: the bar and the rows alike. */
export async function sayAnswer(given: Promise<string | null>, problem: (text: string) => void): Promise<void> {
  let why: string | null;
  try {
    why = await given;
  } catch (err) {
    why = err instanceof Error ? err.message : String(err);
  }
  if (why !== null) problem(why);
}

/** The files the layers of `c` are kept in: not the name of a layer no save has written, which another picture on disk may have. */
const keptLayers = (c: api.Companion): string[] => api.layerRecords(c).flatMap((l) => (l.sha256 === null ? [] : [l.file]));

export interface OutsideDeps {
  bridge: Pick<DrydockBridge, 'watchTextures' | 'onOutside' | 'lookOutside' | 'outsideFile' | 'textureSources' | 'layersLoaded'>;
  host(): DocumentHost;
  /** Runs `fn` when nothing else of the session is under way. */
  queued<T>(fn: () => Promise<T>): Promise<T>;
  say(text: string, kind: MessageKind): void;
  /** No state of the design counts as saved any more: a file on disk doesn't hold its layer. */
  unsaved(): void;
}

export class OutsideEdits {
  private items: Item[] = [];
  private readonly fns = new Set<() => void>();
  /** The files main told of that haven't been asked for yet, with what it said. */
  private readonly news = new Map<string, Exclude<OutsideNews, { what: 'link' }>>();
  /** The files a save left to another program, and the layer each held until then. */
  private readonly former = new Map<string, Former>();
  /** The source files whose list has no hash for them, to be compared with the picture their slot shows, one at a time. */
  private checks: string[] = [];
  /** The source files a note said couldn't be taken in when the design was opened. */
  private readonly noted = new Set<string>();
  /** What each question (keyOf) was last judged against: it is looked at again only once that is another, whatever the look ended in. */
  private readonly judged = new Map<string, Stand>();
  /** The file being given to the worker: the steps that makes are its own, and what it leaves to ask is put down after. */
  private giving: string | null = null;
  /** What main was last asked to watch, and the texture list that came from. */
  private sent = '';
  private from: Surface | undefined;
  /** A design is being opened: what it names isn't watched until its layers are read. */
  private opening = true;
  private handling = false;
  private readonly stop: () => void;

  constructor(private readonly d: OutsideDeps) {
    this.stop = d.bridge.onOutside((n) => this.heard(n));
  }

  /** What waits for the user: those of a layer or texture the state shown has, and of no source file that shows nowhere. */
  get list(): readonly OutsideEdit[] {
    if (!this.items.length) return this.items;
    const s = this.d.host().companion.surface;
    const there = this.items.filter((e) => {
      const t = s?.textures.find((x) => x.id === e.texture);
      return !e.idle && t !== undefined && (e.layer === null ? 'file' in t.source : layersOf(s!, t).some((l) => l.id === e.layer));
    });
    return this.d.host().redoLabel === null ? there : there.map((e) => (loads(e) ? { ...e, dropsRedo: true } : e));
  }
  /** The source files whose change waits for the user, or couldn't be taken in: the list goes on saying what Drydock's picture came from. */
  unsettled(): string[] {
    return [...new Set([...this.items.filter((e) => e.layer === null).map((e) => e.file), ...this.noted, ...this.checks])];
  }
  onChange(fn: () => void): () => void {
    this.fns.add(fn);
    return () => void this.fns.delete(fn);
  }

  /** Another design is on its way in: nothing said of the old one's files counts. */
  reset(): void {
    this.opening = true;
    for (const x of [this.news, this.former, this.noted, this.judged]) x.clear();
    this.checks = [];
    this.from = undefined;
    this.sent = '';
    this.put([]);
  }
  /** Its layers are read: the files it names are watched from here on. */
  opened(): void {
    this.opening = false;
    this.checks = [...sourcesOf(this.d.host().companion)].flatMap(([f, hash]) => (hash === null ? [f] : []));
    this.designChanged();
    void this.checkNext();
  }

  /**
   * Compares the source files with no hash on record with their slots, one after another. Each is read outside the session's
   * queue and compared in a turn of its own there, so nothing waits for them all.
   */
  private async checkNext(): Promise<void> {
    const list = this.checks;
    while (list === this.checks && list.length) {
      const file = list[0]!;
      try {
        const got = sourcesOf(this.d.host().companion).has(file) ? await this.d.bridge.outsideFile(file) : null;
        if (got?.ok) {
          await this.d.queued(async () => {
            const host = this.d.host();
            if (list === this.checks && sourcesOf(host.companion).has(file)) await this.give(host, file, got.bytes, 'auto', { check: got.later ? 'load' : 'tell' });
          });
        }
      } catch (e) {
        console.warn(`the source file ${file} could not be compared`, e);
      }
      list.shift();
    }
  }

  /** The design took a step, or a file of it another name: what is watched follows, and a question whose reason may be gone, or another now, has its file looked at again. */
  designChanged(): void {
    if (this.opening) return;
    this.watch();
    this.again();
    this.handle();
  }

  /** The files of questions that may not be so any more are to be looked at again; whether there are any. */
  private again(): boolean {
    let any = false;
    for (const e of this.items) {
      if (e.file === this.giving || !this.outdated(e)) continue;
      this.judged.set(keyOf(e, e.file), this.stands(e));
      this.news.set(e.file, { what: 'changed', file: e.file });
      any = true;
    }
    return any;
  }

  /** What `e` is judged against now. */
  private stands(e: Use & { file: string }): Stand {
    const s = this.d.host().companion.surface;
    const t = s?.textures.find((x) => x.id === e.texture), l = t && layersOf(s!, t).find((x) => x.id === e.layer);
    const files = [l?.file, l?.mask && 'file' in l.mask ? l.mask.file : undefined];
    const file = files.find((f) => f !== undefined && f === e.file) ?? files[0];
    const { redoLabel, mark } = this.d.host();
    const place = e.layer === null && t && 'file' in t.source && t.source.file === e.file ? JSON.stringify(t.place) : '';
    return { pixels: file === undefined ? undefined : s?.pixels?.[file], place, redo: redoLabel !== null, mark };
  }
  /** Whether what `e` says may not be so any more: the steps to redo are gone, the texture has another place, or the layer has other pixels than when it was last judged. */
  private outdated(e: Item): boolean {
    const now = this.stands(e), was = this.judged.get(keyOf(e, e.file));
    if (e.idle) return was?.place !== now.place || was.redo !== now.redo;
    if (e.because === 'redo' && ((!now.redo && was?.mark !== now.mark) || (e.layer === null && was?.place !== now.place))) return true;
    if (e.layer === null || (e.why !== 'conflict' && e.why !== 'size') || e.because === 'moved' || e.because === 'part' || e.because === 'ship') return false;
    if (!was || was.pixels === now.pixels) return false;
    // One more stroke on a layer that was changed here already: only an undo or a redo can end that.
    return was.redo || now.redo || e.because !== undefined || (e.why === 'size' && !e.mine);
  }

  dispose(): void {
    this.stop();
    this.fns.clear();
  }

  // ------------------------------------------------------------------ from main

  private heard(n: OutsideNews): void {
    if (n.what === 'link') return this.d.say(TEXT.surface.paint.outside.linkedFolder, 'warning');
    this.news.set(n.file, n);
    this.handle();
  }

  /** Takes in what main told of, one file after another, in the session's queue. */
  private handle(): void {
    if (this.handling || !this.news.size) return;
    this.handling = true;
    void this.d.queued(async () => {
      this.handling = false;
      await this.all();
    });
  }
  private async all(): Promise<void> {
    while (this.news.size) {
      const [file, n] = this.news.entries().next().value!;
      this.news.delete(file);
      const host = this.d.host();
      try {
        await this.one(n);
      } catch (e) {
        // A worker lost on the way: the file is asked for again on the new one, once it has the design.
        if (this.d.host() !== host || !(await this.alive(host))) {
          if (!this.news.has(file)) this.news.set(file, n.what === 'changed' ? n : { what: 'changed', file });
          return;
        }
        this.d.say(e instanceof Error ? e.message : String(e), 'problem');
      }
    }
  }
  private async alive(host: DocumentHost): Promise<boolean> {
    return (await host.history()) !== null;
  }
  /** A new worker has the design: what was on its way to the lost one goes to it. */
  resume(): void {
    this.handle();
  }

  /** Before a save: the layers' and the source files are looked at, so one another program changed unheard comes in, or is asked about, first. */
  async look(): Promise<void> {
    const files = [...new Set([...keptLayers(this.d.host().companion), ...sourcesOf(this.d.host().companion).keys()])];
    if (files.length) for (const n of await this.d.bridge.lookOutside(files)) if (n.what !== 'link') this.news.set(n.file, n);
    await this.all();
  }

  /** The uses of `file` now; a file a save left counts as the one its layer had. */
  private uses(file: string): Use[] {
    const now = usesOf(this.d.host().companion, file);
    const was = this.former.get(file);
    return now.length || !was ? now : [{ texture: was.texture, layer: was.layer }];
  }

  private async one(n: Exclude<OutsideNews, { what: 'link' }>): Promise<void> {
    const waiting = this.items.filter((e) => e.file === n.file);
    if (n.what === 'back' && !waiting.length) return;
    const uses = this.uses(n.file);
    if (!uses.length) {
      for (const e of waiting) this.judged.set(keyOf(e, n.file), this.stands(e));
      return this.park(waiting.filter((e) => e.layer === null));
    }
    const before = n.before === true && uses.every((u) => u.layer === null);
    if (n.what === 'gone' || n.what === 'unreadable') return before ? this.note(uses, n.file, n) : this.trouble(uses, n.file, n);
    const host = this.d.host();
    const got = await this.d.bridge.outsideFile(n.file);
    if (host !== this.d.host()) return;
    if (!got.ok) return before ? this.note(uses, n.file, got) : this.trouble(uses, n.file, got);
    this.noted.delete(n.file);
    await this.give(host, n.file, got.bytes, 'auto', before && n.doubt ? { check: 'doubt' } : { before });
  }

  /** These questions about a source file, just judged, have no answer now, as their textures show it nowhere: they are asked again when that changes. */
  private park(items: readonly Item[]): void {
    if (!items.length) return;
    this.put(this.items.map((e) => (items.includes(e) ? { ...e, idle: true } : e)));
  }

  /** A source file found gone or unreadable when the design was opened: the picture in the design stays, and nothing is asked. */
  private note(uses: readonly Use[], file: string, n: { what: 'gone' | 'unreadable' | string; reason?: string }): void {
    this.noted.add(file);
    if (n.what === 'gone') return;
    const { companion } = this.d.host();
    for (const u of uses) this.d.say(outsideWords({ ...u, file, why: 'unreadable', ...(n.reason === undefined ? {} : { reason: n.reason }) }, companion).text, 'warning');
  }

  /** A file that is gone, or can't be read, for each of its uses. One a save has left to another program is no loss to the design. */
  private trouble(uses: readonly Use[], file: string, n: { what: 'gone' | 'unreadable' | string; reason?: string }): void {
    if (this.former.has(file) && !usesOf(this.d.host().companion, file).length) return;
    const why = n.what === 'gone' ? 'gone' : 'unreadable';
    if (uses.some((u) => u.layer !== null)) this.d.unsaved();
    this.put([...this.others(uses), ...uses.map((u) => ({ ...u, file, why, ...(why === 'unreadable' && n.reason !== undefined ? { reason: n.reason } : {}) }) as OutsideEdit)]);
  }

  // ------------------------------------------------------------------ into the design

  /**
   * Gives a file's bytes to the worker, and answers what became of them. `e`: what the user answered about, none for news.
   * `before`: the file was so when the design was opened, so what can't be taken in is a note and no question. `check`:
   * nobody knows that it changed, and only if the picture in the slot shows another is it taken in ('load') or told of
   * ('tell'). 'doubt': it changed, and the ship's picture may have too, so it is told of unless the ship shows it.
   */
  private async give(...a: Parameters<OutsideEdits['given']>): Promise<api.OutsideResult[]> {
    this.giving = a[1];
    try {
      return await this.given(...a);
    } finally {
      this.giving = null;
      // A step of the user's that came in between. Other news has its own turn, also after a load that failed.
      if (this.again()) this.handle();
    }
  }
  private async given(host: DocumentHost, file: string, png: Uint8Array, how: 'auto' | 'use' | 'resample', { e, before, check }: { e?: OutsideEdit; before?: boolean; check?: 'load' | 'tell' | 'doubt' } = {}): Promise<api.OutsideResult[]> {
    const now = usesOf(host.companion, file);
    const former = this.former.get(file);
    const was = e && e.layer !== null ? { texture: e.texture, layer: e.layer, mask: former?.layer === e.layer && former.texture === e.texture && former.mask } : former;
    const into = !now.some((u) => u.layer !== null) && was?.layer != null ? { texture: was.texture, layer: was.layer, mask: was.mask } : undefined;
    const had = into && this.fileOf(into);
    const sources = now.some((u) => u.layer === null) ? await this.sheetSources(host, file) : null;
    if (host !== this.d.host()) return [];
    const layer = into ?? now.find((u) => u.layer !== null);
    const asked = this.items.filter((x) => x.file === file && (!e || (x.texture === e.texture && x.layer === e.layer)));
    for (const u of [...now, ...(layer ? [layer] : []), ...asked]) this.judged.set(keyOf(u, file), this.stands({ texture: u.texture, layer: u.layer, file }));
    const { change, outside } = await host.takeOutside({
      file, png, how, label: TEXT.surface.paint.outside.step(fileName(file)),
      ...(into ? { into } : {}), ...(check ? { check } : {}), ...(e && e.layer === null ? { only: e.texture } : {}), ...(sources ? { sources } : {}),
    });
    if (host !== this.d.host()) return outside;
    if (check === 'tell' || check === 'doubt') {
      for (const r of outside) {
        const name = host.companion.surface?.textures.find((x) => x.id === r.texture)?.name ?? r.texture;
        if (r.done === 'differs' || r.done === 'unsure') this.d.say(TEXT.surface.paint.outside[r.done](file, name), 'note');
        else if (r.done === 'unreadable') this.note([r], file, { what: 'unreadable', ...(r.reason === undefined ? {} : { reason: r.reason }) });
      }
      return outside;
    }
    const unloaded = outside.filter((r) => r.done === 'unloaded');
    if (unloaded.length) await this.load(host, file, png);
    // The layer's own file holds something else than the states before this, or the list has another hash for the source
    // file than it would be saved with: none of them is what is on disk.
    if (outside.some((r) => (r.layer === null ? r.done === 'loaded' : r.done !== 'same' && r.done !== 'unloaded')) && !into) this.d.unsaved();
    // The layer is in this file again, and the one it had until now counts as one it was saved away from.
    if (into && had !== undefined && had !== file && this.fileOf(into) === file) this.former.set(had, into);
    const waits = outside.filter((r) => r.done === 'conflict' || r.done === 'size' || r.done === 'unreadable');
    // The design only opened: which of two pictures is newer is told, not asked.
    const opened = before || check === 'load';
    const left = waits.filter((r) => (r.because === 'ship' ? !opened : !before || r.because === 'redo'));
    for (const r of waits) if (!left.includes(r)) {
      if (r.because === 'ship') {
        // A save before it is settled goes on naming the file it knew, so the next change of either is asked about.
        this.noted.add(file);
        this.d.say(TEXT.surface.paint.outside.unsure(file, host.companion.surface?.textures.find((x) => x.id === r.texture)?.name ?? r.texture), 'note');
      } else if (r.because !== 'part') this.note([{ texture: r.texture, layer: null }], file, { what: 'unreadable', ...(r.reason === undefined ? {} : { reason: r.reason }) });
      else {
        this.noted.add(file);
        this.d.say(TEXT.surface.paint.outside.partClosed(file, host.companion.surface?.textures.find((x) => x.id === r.texture)?.name ?? r.texture), 'warning');
      }
    }
    this.put([
      ...this.others(outside),
      ...left.map((r): OutsideEdit => ({
        texture: r.texture, layer: r.layer, file, why: r.done as 'conflict' | 'size' | 'unreadable',
        ...(r.size ? { size: r.size } : {}), ...(r.because ? { because: r.because } : {}), ...(r.mine ? { mine: true as const } : {}), ...(r.reason !== undefined ? { reason: r.reason } : {}),
      })),
    ]);
    this.park(this.items.filter((x) => asked.includes(x) && x.layer === null && !outside.some((r) => r.texture === x.texture && r.layer === null)));
    const said = change?.notes?.join(' ') ?? '';
    if (said) this.d.say(said, 'note');
    // The texture's sheet showed its layers until now, so it goes on doing so: drawn again as part of this step, unless the
    // file has changed once more already.
    const due = outside.filter((r) => r.commit).map((r) => r.texture);
    if (due.length && !this.news.has(file)) {
      const sheets = await host.commitSheets(due);
      const more = [...sheets.notes, ...sheets.uncommitted.map((u) => TEXT.surface.paint.outside.sheetStays(u.name, u.why))];
      if (more.length) this.d.say([said, ...more].filter(Boolean).join(' '), 'note');
    }
    return outside;
  }

  /** The file the layer (or its painted mask) `u` is kept in now. */
  private fileOf(u: Former): string | undefined {
    const s = this.d.host().companion.surface, t = s?.textures.find((x) => x.id === u.texture);
    const l = t && layersOf(s!, t).find((x) => x.id === u.layer);
    return u.mask ? (l?.mask && 'file' in l.mask ? l.mask.file : undefined) : l?.file;
  }

  /** A layer whose file couldn't be read when the design was opened, and is there now: loaded as an open loads it. */
  private async load(host: DocumentHost, file: string, png: Uint8Array): Promise<void> {
    const { trouble, older, loaded } = await host.loadLayers({ [file]: png });
    if (host !== this.d.host()) return;
    if (loaded.includes(file)) this.d.bridge.layersLoaded([file]);
    for (const n of api.layerNotes(trouble, older)) this.d.say(n, 'warning');
  }

  /** The other textures' source files, by texture id, when a piece of a shared sheet shows `file`: its sheet may be packed again. */
  private async sheetSources(host: DocumentHost, file: string): Promise<Record<string, Uint8Array> | null> {
    const s = host.companion.surface;
    if (!s?.textures.some((t) => 'file' in t.source && t.source.file === file && t.place?.rect)) return null;
    const byId = new Map<string, string>();
    for (const t of s.textures) if ('file' in t.source && t.source.file !== file && t.place?.rect && !(s.unsaved && Object.hasOwn(s.unsaved, t.source.file))) byId.set(t.id, t.source.file);
    if (!byId.size) return null;
    const read = await this.d.bridge.textureSources([...new Set(byId.values())]);
    return Object.fromEntries([...byId].flatMap(([id, f]) => (read[f] ? [[id, read[f]]] : [])));
  }

  // ------------------------------------------------------------------ from the user

  /** The user's answer to `e`: null, or what went wrong in words. */
  answer(e: OutsideEdit, a: OutsideAnswer): Promise<string | null> {
    return this.d.queued(async () => {
      const t = TEXT.surface.paint.outside;
      const same = (x: OutsideEdit): boolean => x.texture === e.texture && x.layer === e.layer && x.file === e.file;
      const held = this.list.find(same);
      if (!held) return t.settled;
      if (a === 'keep') {
        this.put(this.items.filter((x) => !same(x)));
        // The next save writes down that the file is known and wasn't wanted: until then it would load at the next open.
        if (held.layer === null && held.why === 'conflict') this.d.unsaved();
        return null;
      }
      const host = this.d.host();
      try {
        const got: OutsideRead = await this.d.bridge.outsideFile(held.file);
        if (host !== this.d.host()) return t.settled;
        // Try again is no yes to anything: what the file holds now is taken in or asked about as any other is.
        if (got.ok) await this.give(host, held.file, got.bytes, held.why === 'unreadable' ? 'auto' : a, { e: held });
        else this.trouble([held], held.file, got);
      } catch (err) {
        return err instanceof Error ? err.message : String(err);
      }
      const left = this.list.find(same);
      return left ? outsideWords(left, host.companion).text : null;
    });
  }

  // ------------------------------------------------------------------ the session's saves

  /** A save put layers in other files (`layers`: by the name each had, its file now): those another program saved (`theirs`) stay watched, for the layer they held. */
  saved(layers: Readonly<Record<string, { file: string }>>, theirs: readonly string[], moved: boolean): void {
    const c = this.d.host().companion;
    if (moved) {
      const files = [...new Set(this.items.filter((e) => e.why !== 'gone').map((e) => e.file))];
      if (files.length) this.d.say(TEXT.surface.paint.outside.leftBehind(files.join(', ')), 'note');
      for (const x of [this.former, this.noted, this.judged]) x.clear();
      this.put([]);
    } else {
      for (const f of theirs) {
        const use = layers[f] && usesOf(c, layers[f]!.file).find((u) => u.layer !== null);
        if (!use) continue;
        const own = { ...use, mask: false };
        this.former.set(f, { ...use, mask: this.fileOf(own) !== layers[f]!.file });
      }
      // A file that was gone is written again; a layer asked about is kept in its own file now.
      this.put(this.items.filter((e) => !(e.why === 'gone' && e.layer !== null && layers[e.file])).map((e) => (e.why === 'conflict' && e.layer !== null && this.former.has(e.file) && !usesOf(c, e.file).length ? { ...e, because: 'moved' as const } : e)));
    }
    this.watch();
  }

  // ------------------------------------------------------------------

  private others(uses: readonly Use[]): OutsideEdit[] {
    return this.items.filter((e) => !uses.some((u) => u.texture === e.texture && u.layer === e.layer));
  }

  private put(items: OutsideEdit[]): void {
    if (!items.length && !this.items.length) return;
    this.items = items;
    for (const fn of [...this.fns]) fn();
  }

  /** Asks main to watch the files the design names now, when they are others than before. A design with none never asks. */
  private watch(): void {
    const s = this.d.host().companion.surface;
    if (s === this.from && !this.former.size && !this.items.length) return;
    this.from = s;
    const files = new Set<string>([...keptLayers(this.d.host().companion), ...this.former.keys(), ...this.items.map((e) => e.file)]);
    const sources = sourcesOf(this.d.host().companion);
    for (const f of sources.keys()) files.add(f);
    const key = [...files].sort().join('\n');
    if (key === this.sent) return;
    this.sent = key;
    this.d.bridge.watchTextures([...files], Object.fromEntries([...sources].flatMap(([f, hash]) => (hash === null ? [] : [[f, hash]]))));
  }
}
