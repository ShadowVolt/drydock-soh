// SPDX-License-Identifier: MIT
// A window that shows one text to read (the About window's pattern): the diagnostics before they go on the clipboard,
// and the guide. One of each at most. Its page gets the text and can ask for a copy, for a web link of
// that text to be opened, for its text to be larger or smaller, or for a close; it never sends text of its own.
import { READER_CHANNELS, type ReaderDoc, zoomed } from '../shared/report';

export interface ReaderWindowLike {
  readonly webContents: { readonly mainFrame: unknown; setZoomFactor?(factor: number): void };
  isDestroyed(): boolean;
  close(): void;
  on(event: 'closed', fn: () => void): unknown;
}

type Sender = { sender: unknown; senderFrame: unknown };
type IpcLike = {
  handle(channel: string, fn: (e: Sender) => unknown): void;
  on(channel: string, fn: (e: Sender, url?: unknown) => unknown): void;
};

export class ReaderWindows {
  private readonly open = new Map<ReaderWindowLike, ReaderDoc>();

  constructor(
    private readonly d: {
      create(title: string, markdown: boolean): ReaderWindowLike;
      copy(text: string): void;
      open(url: string): void;
      /** The size of the text in percent, kept in the settings. */
      zoom?: { read(): number; save(percent: number): void };
    },
  ) {}

  /** Shows `doc`; a window already showing that title closes first, so what is read is what is new. */
  show(doc: ReaderDoc): void {
    for (const [w, shown] of this.open) if (shown.title === doc.title && !w.isDestroyed()) w.close();
    const w = this.d.create(doc.title, doc.markdown);
    this.open.set(w, doc);
    w.on('closed', () => void this.open.delete(w));
  }

  /** The window a call came from, when it is one of these windows' main frame. */
  private from(e: Sender): [ReaderWindowLike, ReaderDoc] | null {
    for (const [w, doc] of this.open) {
      if (!w.isDestroyed() && e.sender === w.webContents && e.senderFrame !== null && e.senderFrame === w.webContents.mainFrame) return [w, doc];
    }
    return null;
  }

  register(ipc: IpcLike): void {
    ipc.handle(READER_CHANNELS.doc, (e) => {
      const at = this.from(e);
      if (!at) throw new Error('Not a reader window.');
      // The page asks for this once it is loaded, so the size set now stays.
      if (this.d.zoom) at[0].webContents.setZoomFactor?.(this.d.zoom.read() / 100);
      return at[1];
    });
    ipc.on(READER_CHANNELS.copy, (e) => {
      const at = this.from(e);
      if (at?.[1].copy) this.d.copy(at[1].text);
    });
    ipc.on(READER_CHANNELS.open, (e, url) => {
      const at = this.from(e);
      // Only a web address the shown text, or one of its pages, links to.
      if (at && typeof url === 'string' && url.startsWith('https://') && [at[1].text, ...(at[1].pages ?? []).map((p) => p.text)].some((t) => t.includes(`](${url})`))) this.d.open(url);
    });
    ipc.on(READER_CHANNELS.zoom, (e, step) => {
      const at = this.from(e);
      if (!at || !this.d.zoom || (step !== -1 && step !== 0 && step !== 1)) return;
      const percent = zoomed(this.d.zoom.read(), step);
      this.d.zoom.save(percent);
      // Zoomed by the system, the page reflows as in a smaller window.
      for (const w of this.open.keys()) if (!w.isDestroyed()) w.webContents.setZoomFactor?.(percent / 100);
    });
    ipc.on(READER_CHANNELS.close, (e) => this.from(e)?.[0].close());
  }
}
