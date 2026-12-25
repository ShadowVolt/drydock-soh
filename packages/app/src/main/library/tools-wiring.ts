// SPDX-License-Identifier: MIT
// How the game library service is handed to Claude's library tools (mcp-backend's `library` option). A function of its
// own so a test reaches it: main.ts only calls it.
import type { LibraryListView } from '../../shared/library';
import type { AppToolHostOptions } from '../mcp-backend';
import type { TabId } from '../tabs';
import type { LibraryService } from './service';

/**
 * The library option of the app's tool host over `service`. Its list request is the panel's plain list, never one that
 * asks the game to refresh (a refresh makes the game read its whole library again; Claude's tools never send one).
 */
export function libraryForTools(
  service: Pick<LibraryService, 'unavailable' | 'lastList' | 'list'>,
  listed: (id: TabId, view: LibraryListView) => void,
): NonNullable<AppToolHostOptions['library']> {
  return {
    unavailable: () => service.unavailable(),
    lastList: () => service.lastList(),
    list: (id) => service.list(id, false),
    listed,
  };
}
