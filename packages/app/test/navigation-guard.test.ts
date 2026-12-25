// SPDX-License-Identifier: MIT
// The app-wide navigation guard (main/navigation-guard.ts), with a webContents stood in for: every move a page asks for
// is stopped, every window it opens denied, and a move to about:blank (which Electron 45 commits without will-navigate)
// is undone by loading the page again. Main's own loads pass. The About window's return is checked end to end by the
// smoke ("About").
import { EventEmitter } from 'node:events';
import { describe, expect, it } from 'vitest';
import { guardNavigation, isBlank, onBlank } from '../src/main/navigation-guard';

class FakeContents extends EventEmitter {
  destroyed = false;
  opener: (() => { action: string }) | null = null;
  loads: string[] = [];
  setWindowOpenHandler(fn: () => { action: 'deny' }): void {
    this.opener = fn;
  }
  loadURL(url: string): Promise<void> {
    this.loads.push(url);
    this.commit(url);
    return Promise.resolve();
  }
  isDestroyed(): boolean {
    return this.destroyed;
  }
  /** The page asks to move: true when it went ahead (nothing called preventDefault). */
  ask(url: string): boolean {
    let stopped = false;
    this.emit('will-navigate', { url, preventDefault: () => void (stopped = true) });
    return !stopped;
  }
  /** A main-frame navigation commits. */
  commit(url: string): void {
    this.emit('did-navigate', {}, url);
  }
}

const PAGE = 'file:///C:/app/dist/renderer/about.html';

describe('the navigation guard', () => {
  it('a move the page asks for is stopped, and a page sent to about:blank is loaded again', () => {
    const wc = new FakeContents();
    guardNavigation(wc);
    wc.commit(PAGE);
    // A move the page asks for: stopped where Electron asks.
    expect(wc.ask('https://example.invalid/')).toBe(false);
    expect(wc.ask('file:///')).toBe(false);
    expect(wc.opener?.()).toEqual({ action: 'deny' });
    // about:blank commits without asking: the page is loaded again at once.
    wc.commit('about:blank');
    expect(wc.loads).toEqual([PAGE]);
    wc.commit('about:blank#x');
    expect(wc.loads).toEqual([PAGE, PAGE]);
  });

  it("the About window's reload still works", () => {
    const wc = new FakeContents();
    const said: string[] = [];
    guardNavigation(wc, (m) => void said.push(m));
    // Main's own loads aren't asked for, so they pass: the first load, a reload, another page main loads.
    wc.commit(PAGE);
    wc.commit(PAGE);
    wc.commit(`${PAGE}?again`);
    expect(wc.loads).toEqual([]);
    // The page it goes back to is the last one main loaded.
    wc.commit('about:blank');
    expect(wc.loads).toEqual([`${PAGE}?again`]);
    expect(said).toHaveLength(1);
  });

  it('a view that never loaded a page, or is gone, is left as it is', () => {
    const fresh = new FakeContents();
    guardNavigation(fresh);
    fresh.commit('about:blank');
    expect(fresh.loads).toEqual([]);
    const gone = new FakeContents();
    guardNavigation(gone);
    gone.commit(PAGE);
    gone.destroyed = true;
    gone.commit('about:blank');
    expect(gone.loads).toEqual([]);
  });

  it('isBlank knows about:blank with a query or fragment, and nothing else', () => {
    for (const u of ['about:blank', 'about:blank#top', 'about:blank?x', 'ABOUT:BLANK']) expect(isBlank(u), u).toBe(true);
    for (const u of ['about:blankx', 'about:srcdoc', PAGE, 'https://about.blank/', '']) expect(isBlank(u), u).toBe(false);
  });

  it("a design tab's move to about:blank goes to its own reload, not the plain one", () => {
    const tab = new FakeContents();
    const plain = new FakeContents();
    const own: string[] = [];
    guardNavigation(tab);
    guardNavigation(plain);
    onBlank(tab, (home) => void own.push(home));
    for (const wc of [tab, plain]) {
      wc.commit(PAGE);
      wc.commit('about:blank');
    }
    // The tab gets the page's last app URL to load: about:blank is the current entry by then.
    expect(own).toEqual([PAGE]);
    expect(tab.loads).toEqual([]);
    expect(plain.loads).toEqual([PAGE]);
  });
});
