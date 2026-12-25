// SPDX-License-Identifier: MIT
// The build id Help › About Drydock shows (vite.main.config.ts writes it into main.js as __DRYDOCK_BUILD__): the git
// short hash of the commit built and the build date in UTC, "unknown" for the hash when git isn't there. A build from a
// tree with uncommitted changes to tracked files gets a + after the hash, so a try build never passes for its commit.

/**
 * "9484ea2d, 2026-12-14", or "9484ea2d+, 2026-12-14" when `gitStatus` (`git status --porcelain --untracked-files=no`)
 * lists a change. Either may throw: no hash reads as unknown, and a status that fails adds no mark.
 */
export function buildId(gitHash: () => string, now: Date, gitStatus: () => string = () => ''): string {
  let hash = '';
  try {
    hash = gitHash().trim();
  } catch {
    hash = '';
  }
  const date = now.toISOString().slice(0, 10);
  if (!/^[0-9a-f]{4,40}$/.test(hash)) return `unknown, ${date}`;
  let changed = false;
  try {
    changed = gitStatus().trim() !== '';
  } catch {
    changed = false;
  }
  return `${hash}${changed ? '+' : ''}, ${date}`;
}
