// SPDX-License-Identifier: MIT
// What main (main/update.ts) tells the app's windows about a newer Drydock. Nothing here has an address or a file name:
// the pages show a state and pass on a click.

export type UpdateStatus =
  /** No address is built in yet, so nothing is asked. */
  | { is: 'noAddress' }
  /** `at`: when it was last asked, ms since 1970, or null. `on`: whether it is asked once a day by itself. */
  | { is: 'idle'; at: number | null; on: boolean }
  | { is: 'checking' }
  | { is: 'current'; at: number }
  /** A newer one is there. `install` false: this copy (a zip or tar.gz) can't replace itself and gets the release's page. */
  | { is: 'available'; version: string; bytes: number; install: boolean }
  | { is: 'fetching'; version: string; share: number }
  /** Fetched and its signature right: Update and Restart goes on. */
  | { is: 'ready'; version: string }
  /** `why` in a sentence for the user. */
  | { is: 'failed'; why: string };

/** What a page may ask: `get` fetches the update, or opens the release's page where it can't be installed; `restart` installs one that is ready. */
export type UpdateCall = 'check' | 'get' | 'restart';

export function isUpdateCall(c: unknown): c is UpdateCall {
  return c === 'check' || c === 'get' || c === 'restart';
}

/** Initial metadata shown inside the dedicated Updates window. */
export interface UpdateWindowInfo {
  readonly version: string;
  readonly build: string;
  readonly checkForUpdates: boolean;
  readonly status: UpdateStatus;
}

/** The dedicated Updates window's IPC bridge (`window.drydockUpdate`). */
export interface UpdateBridge {
  info(): Promise<UpdateWindowInfo>;
  call(c: UpdateCall): void;
  setDailyCheck(on: boolean): Promise<void>;
  onStatus(fn: (s: UpdateStatus) => void): () => void;
  onDailyCheck(fn: (on: boolean) => void): () => void;
  close(): void;
}

export const UPDATE_CHANNELS = Object.freeze({
  info: 'drydock-update:info',
  call: 'drydock-update:call',
  daily: 'drydock-update:daily',
  close: 'drydock-update:close',
  // main to page
  status: 'drydock-update:status',
  dailyChanged: 'drydock-update:daily-changed',
} as const);
