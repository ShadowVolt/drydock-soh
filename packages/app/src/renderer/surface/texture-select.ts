// SPDX-License-Identifier: MIT
// The design's textures as one row, for where the texture list isn't: the UV editor and the layers on another tab than
// Surface. It picks the same texture the list does.
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import type { ChosenTexture } from './chosen-texture';
import { listOf } from './paint/layer-rules';

export class TextureSelect {
  readonly element = document.createElement('label');
  private readonly select = document.createElement('select');
  private readonly off: () => void;

  constructor(private readonly texture: ChosenTexture, private readonly host: () => DocumentHost) {
    const t = TEXT.surface.textureSelect;
    this.element.className = 'texture-select';
    const word = document.createElement('span');
    word.textContent = t.label;
    this.select.dataset.field = 'pickedTexture';
    this.select.title = t.tip;
    this.select.addEventListener('change', () => texture.set(this.select.value || null));
    this.element.append(word, this.select);
    this.off = texture.onChange(() => this.refresh());
    this.refresh();
  }

  /** The list and the pick as they are now. */
  refresh(): void {
    if (this.element.hidden) return;
    const list = listOf(this.host())?.textures ?? [];
    this.select.replaceChildren(...[['', TEXT.surface.textureSelect.none] as const, ...list.map((x) => [x.id, x.name] as const)].map(([id, name]) => {
      const o = document.createElement('option');
      o.value = id;
      o.textContent = name;
      return o;
    }));
    this.select.value = this.texture.now ?? '';
  }

  show(on: boolean): void {
    this.element.hidden = !on;
    this.refresh();
  }

  dispose(): void {
    this.off();
    this.element.remove();
  }
}
