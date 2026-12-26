// SPDX-License-Identifier: MIT
// Renderer entry for update.html (the dedicated Updates window). Displays the running version and build, live
// UpdateStatus states with a progress bar during fetching, the matching action button, and the daily check toggle.
// Every string comes from TEXT and is assigned via textContent.
import { TEXT } from '../shared/text';
import type { UpdateBridge, UpdateCall, UpdateStatus, UpdateWindowInfo } from '../shared/update';

declare global {
  interface Window {
    drydockUpdate: UpdateBridge;
  }
}

const bridge = window.drydockUpdate;
const T = TEXT.updates;

const $ = <E extends HTMLElement = HTMLElement>(id: string): E => document.getElementById(id) as E;

let pendingCall: UpdateCall | null = null;

function describeStatus(s: UpdateStatus): { text: string; button?: [label: string, call: UpdateCall, primary: boolean]; progress?: number } {
  switch (s.is) {
    case 'noAddress':
      return { text: T.noAddress };
    case 'idle': {
      const last = s.at === null ? T.neverAsked : T.asked(new Date(s.at).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }));
      return { text: s.on ? last : `${last} ${T.dailyOff}`, button: [T.checkNow, 'check', false] };
    }
    case 'checking':
      return { text: T.checking };
    case 'current':
      return { text: T.current, button: [T.checkNow, 'check', false] };
    case 'available': {
      const out = T.available(s.version, T.size(s.bytes));
      return s.install
        ? { text: out, button: [T.download, 'get', true] }
        : { text: `${out} ${T.byHand}`, button: [T.openPage, 'get', true] };
    }
    case 'fetching': {
      const percent = Math.max(0, Math.min(100, Math.round(s.share * 100)));
      return { text: T.fetching(s.version, percent), progress: percent };
    }
    case 'ready':
      return { text: T.ready(s.version), button: [T.restart, 'restart', true] };
    case 'failed':
      return { text: s.why, button: [T.checkNow, 'check', false] };
  }
}

function drawStatus(s: UpdateStatus): void {
  const card = $('status-card');
  const textEl = $('status-text');
  const action = $<HTMLButtonElement>('action');
  const progress = $('progress');
  const bar = $('progress-bar');
  const daily = $<HTMLInputElement>('daily-check');

  const view = describeStatus(s);
  card.dataset.state = s.is;
  textEl.textContent = view.text;
  daily.disabled = s.is === 'noAddress';

  if (view.button) {
    const [label, call, primary] = view.button;
    pendingCall = call;
    action.textContent = label;
    action.classList.toggle('primary', primary);
    action.hidden = false;
  } else {
    pendingCall = null;
    action.hidden = true;
    action.textContent = '';
    action.classList.remove('primary');
  }

  if (view.progress !== undefined) {
    progress.hidden = false;
    progress.setAttribute('aria-valuenow', String(view.progress));
    bar.style.width = `${view.progress}%`;
  } else {
    progress.hidden = true;
    progress.setAttribute('aria-valuenow', '0');
    bar.style.width = '0%';
  }
}

function showInfo(info: UpdateWindowInfo): void {
  $('name').textContent = TEXT.app.name;
  $('version').textContent = TEXT.about.version(info.version, info.build);
  const daily = $<HTMLInputElement>('daily-check');
  daily.checked = info.checkForUpdates;
  drawStatus(info.status);
  document.body.dataset.state = 'ready';
}

$('daily-label').textContent = T.dailyCheck;
$('daily-note').textContent = T.dailyCheckNote;
$('close').textContent = T.close;

$('action').addEventListener('click', () => {
  if (pendingCall !== null) bridge.call(pendingCall);
});

$<HTMLInputElement>('daily-check').addEventListener('change', (e) => {
  const box = e.currentTarget as HTMLInputElement;
  void bridge.setDailyCheck(box.checked);
});

$('close').addEventListener('click', () => bridge.close());

// Esc closes the window, as a dialog's would.
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') bridge.close();
});

bridge.onStatus(drawStatus);
bridge.onDailyCheck((on) => {
  $<HTMLInputElement>('daily-check').checked = on;
});
void bridge.info().then(showInfo);
