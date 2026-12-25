// SPDX-License-Identifier: MIT
// The game's small picture for a module, drawn beside its name as the game's Design Properties does (api.moduleIconFile
// names the file). The build copies core's pictures to dist/assets/pictures (vite-assets.ts), and the pages sit in
// dist/renderer, so the page reads them from `../assets/pictures/`, as its fonts are read from `../assets/fonts/`.
import * as api from '@drydock-soh/core/api';

/** Where the page reads a module's picture, or null for a module without one. */
export function moduleIconUrl(cid: number | null | undefined): string | null {
  if (cid === null || cid === undefined) return null;
  const file = api.moduleIconFile(cid);
  return file === null ? null : `../assets/pictures/${file}`;
}

/** An img for a module's picture, shown or hidden by `setModuleIcon`. */
export function moduleIcon(cls = 'module-icon'): HTMLImageElement {
  const img = document.createElement('img');
  img.className = cls;
  img.alt = '';
  img.draggable = false;
  img.hidden = true;
  return img;
}

/** Points `img` at module `cid`'s picture; hidden when there is none. Touches the node only when it changes. */
export function setModuleIcon(img: HTMLImageElement, cid: number | null | undefined): void {
  const url = moduleIconUrl(cid);
  img.hidden = url === null;
  if (url !== null && img.dataset.url !== url) {
    img.dataset.url = url;
    img.src = url;
  }
}
