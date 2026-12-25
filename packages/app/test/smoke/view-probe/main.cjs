// SPDX-License-Identifier: MIT
// The view probe: a tiny Electron app, no app code, laid out as the design tabs will be. Window A has its own page (the
// shell) and two WebContentsView children a1 and a2, each under a 30 px strip; window B has one view b1. Every page is
// page.html. view-probe.smoke.test.ts drives it through globalThis.probe and records what Electron does.
// Env: PROBE_USER_DATA, a folder for Electron's own data; PROBE_WATCH_PID, the test's pid: the probe quits once it is
// gone, so a test runner killed mid-run leaves no Electron behind.
'use strict';
const { app, BrowserWindow, WebContentsView } = require('electron');
const path = require('node:path');

// Whether Playwright's launch already passes a remote debugging port (the plan's Q6 route), read by the test.
console.log(`PROBE argv ${JSON.stringify(process.argv.slice(1))}`);

if (process.env.PROBE_USER_DATA) app.setPath('userData', process.env.PROBE_USER_DATA);
const watch = Number(process.env.PROBE_WATCH_PID);
if (watch) {
  setInterval(() => {
    try {
      process.kill(watch, 0);
    } catch {
      app.exit(0);
    }
  }, 1000).unref();
}

const STRIP = 30;
const PAGE = path.join(__dirname, 'page.html');
const PREFS = { sandbox: true, contextIsolation: true, nodeIntegration: false };

app.whenReady().then(() => {
  const events = [];
  const watchContents = (wc, name) => {
    wc.on('focus', () => events.push(`${name} wc focus`));
    wc.on('blur', () => events.push(`${name} wc blur`));
    wc.on('before-input-event', (_e, input) => {
      if (input.type === 'keyDown') events.push(`${name} input ${input.code || input.key}`);
    });
  };
  const makeWindow = (name, x) => {
    const w = new BrowserWindow({ x, y: 40, width: 800, height: 600, title: `probe ${name}`, webPreferences: PREFS });
    w.on('focus', () => events.push(`${name} focus`));
    w.on('blur', () => events.push(`${name} blur`));
    watchContents(w.webContents, `${name} shell`);
    void w.loadFile(PAGE, { query: { v: `${name}-shell` } });
    return w;
  };
  const makeView = (w, name) => {
    const v = new WebContentsView({ webPreferences: PREFS });
    w.contentView.addChildView(v);
    const [width, height] = w.getContentSize();
    v.setBounds({ x: 0, y: STRIP, width, height: Math.max(0, height - STRIP) });
    watchContents(v.webContents, name);
    void v.webContents.loadFile(PAGE, { query: { v: name } });
    return v;
  };
  const A = makeWindow('A', 40);
  const a1 = makeView(A, 'a1');
  const a2 = makeView(A, 'a2');
  const B = makeWindow('B', 880);
  const b1 = makeView(B, 'b1');
  globalThis.probe = { A, B, a1, a2, b1, events };
});

app.on('window-all-closed', () => app.quit());
