// SPDX-License-Identifier: MIT
// The first run's welcome: the start page's settings to set once, shown in the first empty window where the recent files
// stand afterwards. It is no dialog and nothing has to be answered. It goes when a design opens in that window, and
// Help › Welcome brings it back. That it was shown is a file of its own in the settings folder, so the settings file has no part in it.
import * as nodeFs from 'node:fs';
import { join } from 'node:path';
import type { WinId } from './tabs';

export type WelcomeFs = Pick<typeof nodeFs, 'existsSync' | 'mkdirSync' | 'writeFileSync'>;

export class Welcome {
  /** The window that shows it now. */
  private at: WinId | null = null;
  /** It goes to the next empty window that draws. */
  private pending: boolean;
  private readonly file: string;

  constructor(
    private readonly dir: string,
    private readonly fs: WelcomeFs = nodeFs,
  ) {
    this.file = join(dir, 'welcome-shown');
    this.pending = !fs.existsSync(this.file);
  }

  /** Whether window `win`, with no tab (`empty`) or with tabs, shows it as its strip is drawn. */
  shows(win: WinId, empty: boolean): boolean {
    if (!empty) {
      if (this.at === win) this.at = null;
      return false;
    }
    if (this.pending) {
      this.pending = false;
      this.at = win;
      try {
        this.fs.mkdirSync(this.dir, { recursive: true });
        this.fs.writeFileSync(this.file, '');
      } catch {
        // It shows again next time: nothing worse.
      }
    }
    return this.at === win;
  }

  /** Help › Welcome: the next empty window that draws shows it, whichever showed it before. */
  askAgain(): void {
    this.at = null;
    this.pending = true;
  }
}
