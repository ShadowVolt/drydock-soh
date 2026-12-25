// SPDX-License-Identifier: MIT
// Loaded into the main process of every Electron a hidden run starts, before its app (hidden.ts: an argument, or
// NODE_OPTIONS for one that a test's program starts). Somebody works at the PC meanwhile: no window may be seen, come to the front, take the keys
// or the mouse. So what would do that is stood in for: which window and which page has the focus is kept here, with the events
// that come with it, and never asked of the system; and the page's pointer lock is one in name alone. The test's own keys and
// mouse go to the page without the system either way.
'use strict';
if (process.versions.electron && process.type === 'browser' && process.env.DRYDOCK_SMOKE_HIDDEN === '1' && !globalThis.hiddenStands) {
  globalThis.hiddenStands = true;
  // The app reads its arguments: this file isn't one of them.
  const at = process.argv.findIndex((x) => x.endsWith('hidden-main.cjs'));
  if (at > 0) process.argv.splice(at - 1, 2);
  setImmediate(stand);
  // DRYDOCK_SMOKE_DUMPS=<folder>: a crash of any of the app's processes leaves its dump there, and is sent nowhere.
  if (process.env.DRYDOCK_SMOKE_DUMPS) {
    const { app, crashReporter } = require('electron');
    app.setPath('crashDumps', process.env.DRYDOCK_SMOKE_DUMPS);
    crashReporter.start({ uploadToServer: false });
  }
}

/** Run in each page: a lock that is granted to whoever asks and holds nothing. Movements come from the test's own mouse. */
function pageLock() {
  if (globalThis.lockStandIn) return;
  globalThis.lockStandIn = true;
  let held = null;
  const to = (e) => new Promise((done) => setTimeout(() => {
    if (held !== e) {
      held = e;
      document.dispatchEvent(new Event('pointerlockchange', { bubbles: true }));
    }
    done();
  }));
  Object.defineProperty(Document.prototype, 'pointerLockElement', { configurable: true, get: () => held });
  Element.prototype.requestPointerLock = function () { return to(this); };
  Document.prototype.exitPointerLock = function () { void to(null); };
}

function stand() {
  const { app, screen, webContents, BrowserWindow } = require('electron');
  globalThis.reallyFocused = [];
  const P = BrowserWindow.prototype;
  const real = { show: P.showInactive, hide: P.hide, isFocused: P.isFocused };
  /** The window in front, those behind it from the last one, and the page each window gives the keys to. */
  let front = null;
  let order = [];
  const pageOf = new Map();
  /** The place each maximized window goes back to. */
  const small = new Map();
  const live = (w) => w && !w.isDestroyed();
  const tell = (x, what) => setImmediate(() => void (live(x) && x.emit(what, { preventDefault() {} })));
  const page = (w) => {
    const p = pageOf.get(w);
    return live(p) ? p : live(w) ? w.webContents : null;
  };
  const toFront = (w) => {
    if (front === w) return;
    const was = front;
    front = w;
    if (live(was)) {
      tell(was, 'blur');
      app.emit('browser-window-blur', {}, was);
      tell(page(was), 'blur');
    }
    if (!live(w)) return;
    order = [w, ...order.filter((x) => x !== w)];
    tell(w, 'focus');
    app.emit('browser-window-focus', {}, w);
    tell(page(w), 'focus');
  };
  const gone = (w) => {
    order = order.filter((x) => x !== w);
    if (front === w) toFront(order.find((x) => live(x) && x.isVisible()) ?? null);
  };

  P.show = function () { real.show.call(this); toFront(this); };
  P.focus = function () { if (this.isVisible()) toFront(this); };
  P.blur = function () { if (front === this && order.length > 1) toFront(order[1]); };
  P.hide = function () { real.hide.call(this); gone(this); };
  P.moveTop = function () {};
  P.setAlwaysOnTop = function () {};
  P.isFocused = function () { return front === this; };
  BrowserWindow.getFocusedWindow = () => (live(front) ? front : null);
  P.maximize = function () {
    if (!small.has(this)) small.set(this, this.getBounds());
    this.setBounds(screen.getDisplayMatching(this.getBounds()).workArea);
    if (!this.isVisible()) this.show();
    this.emit('maximize');
  };
  P.unmaximize = function () {
    const at = small.get(this);
    if (!at) return;
    small.delete(this);
    this.setBounds(at);
    this.emit('unmaximize');
  };
  P.isMaximized = function () { return small.has(this); };

  // A window made without a word on `show` comes up in front as it is made, before anybody can hold it. Electron reads the word off the
  // options, so they inherit a no, and the window is shown from here.
  let shows = false;
  Object.defineProperty(Object.prototype, 'show', {
    configurable: true,
    get() {
      if (!Object.hasOwn(this, 'webPreferences')) return undefined;
      shows = true;
      return false;
    },
    set(value) { Object.defineProperty(this, 'show', { value, configurable: true, enumerable: true, writable: true }); },
  });

  app.on('browser-window-created', (_e, w) => {
    if (shows) setImmediate(() => void (live(w) && w.show()));
    shows = false;
    w.setOpacity(0);
    // Windows gives the focus of a window that closes to the next one, whoever asked: it may not be one of these.
    w.setFocusable(false);
    w.setSkipTaskbar(true);
    w.setIgnoreMouseEvents(true);
    // Windows gives a window its button in the taskbar as it is shown, also one that was told to have none before.
    w.on('show', () => w.setSkipTaskbar(true));
    // The system's own focus must never come: hidden.ts looks here.
    w.on('focus', () => void (real.isFocused.call(w) && globalThis.reallyFocused.push(w.getTitle())));
    w.on('closed', () => {
      small.delete(w);
      pageOf.delete(w);
      gone(w);
    });
  });
  // A page's focus() brings its window forward on Windows, and that window's other pages lose the keys.
  app.on('web-contents-created', (_e, c) => {
    c.focus = () => {
      const w = BrowserWindow.fromWebContents(c);
      if (!w) return;
      const was = page(w);
      const had = front === w && was === c;
      pageOf.set(w, c);
      if (front !== w) return toFront(w);
      if (had) return;
      tell(was, 'blur');
      tell(c, 'focus');
    };
    c.isFocused = () => live(front) && page(front) === c;
    c.on('dom-ready', () => void c.executeJavaScript(`(${pageLock})()`).catch(() => undefined));
  });
  webContents.getFocusedWebContents = () => page(front);
}
