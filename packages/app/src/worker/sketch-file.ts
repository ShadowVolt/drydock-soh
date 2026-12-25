// SPDX-License-Identifier: MIT
// How a status note names a Sketch's image file: never the whole path a design stores (a path on someone's computer,
// perhaps through the account folder). The home folder shows as ~ (recent-files.ts shownFolder), and a long path is cut
// from the front, its file name kept.
import { homedir } from 'node:os';
import { shownFolder } from '../main/recent-files';

/** The longest file text a note shows. */
export const SHOWN_FILE_LIMIT = 60;

/** `stored` as a note shows it: the home folder as ~, cut to SHOWN_FILE_LIMIT characters with its end kept. */
export function sketchShownFile(stored: string, home: string | null = safeHome(), platform: NodeJS.Platform = process.platform): string {
  const shown = shownFolder(stored, home, platform);
  return shown.length > SHOWN_FILE_LIMIT ? `…${shown.slice(-(SHOWN_FILE_LIMIT - 1))}` : shown;
}

function safeHome(): string | null {
  try {
    return homedir();
  } catch {
    return null;
  }
}
