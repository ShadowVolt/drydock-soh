// SPDX-License-Identifier: MIT
// Who the ship is for, in the right column while nothing is picked: the eye height of its players and of the largest of them, typed or read from a character file of the game's. It is
// kept with the ship; the file isn't.
import * as api from '@drydock-soh/core/api';
import { op } from '@drydock-soh/core-rs';
import { TEXT } from '../../../shared/text';
import { el } from '../../systems/dom';
import type { InteriorDeps } from '../deps';
import { button, form, lengthField, shown } from '../joint-form';
import { HUMAN_EYE_FT, PLAYER_EYES_FT, playersOf } from '../players';

const near = (a: number, b: number): boolean => Math.abs(a - b) < 1e-4;
/** Such a file has 32 bytes: a larger one is none. */
const MOST_BYTES = 256;

/** The eye height of the character in a file; null for a file that has none. */
export function eyeOf(file: Uint8Array): number | null {
  if (file.length > MOST_BYTES) return null;
  try {
    return op('preview.character', { file }).eyeFt;
  } catch {
    return null;
  }
}

/** The sizes as the edit takes them: nothing for a human, and the largest only where they are larger. */
export function sizesFor(eyeFt: number, largest: number | null): { readonly eyeFt?: number; readonly largestEyeFt?: number } {
  const larger = largest !== null && largest > eyeFt + 1e-4;
  return { ...(near(eyeFt, HUMAN_EYE_FT) ? {} : { eyeFt }), ...(larger ? { largestEyeFt: largest } : {}) };
}

export class PlayerSizePanel {
  readonly element = el('div', 'player-size');
  private readonly t = TEXT.interior.players;
  private readonly eye = this.field(this.t.eye, this.t.eyeTip, (ft) => this.set(ft, this.largestNow));
  private readonly largest = this.field(this.t.largest, this.t.largestTip, (ft) => this.set(this.eyeNow, ft));
  private readonly human = button(this.t.human, () => this.set(HUMAN_EYE_FT, null));

  constructor(private readonly d: InteriorDeps) {
    this.element.append(el('div', 'tool-title', this.t.title), form(this.eye, this.largest, this.human));
  }

  private field(label: string, tip: string, set: (ft: number) => void): ReturnType<typeof lengthField> {
    const f = lengthField(() => this.d.ctx.units(), label, set, { tip, least: PLAYER_EYES_FT[0], most: PLAYER_EYES_FT[1] });
    const file = button(this.t.file, () => this.read(set));
    file.title = this.t.fileTip;
    f.el.append(file);
    return f;
  }
  private get eyeNow(): number {
    return playersOf(this.d)?.eyeFt ?? HUMAN_EYE_FT;
  }
  private get largestNow(): number | null {
    return playersOf(this.d)?.largestEyeFt ?? null;
  }

  show(): void {
    this.eye.show(this.eyeNow);
    this.largest.show(this.largestNow ?? this.eyeNow);
    shown(this.human, playersOf(this.d) !== null);
  }

  /** Asks for a character file and takes its size. */
  private read(set: (ft: number) => void): void {
    const input = el('input');
    input.type = 'file';
    input.accept = '.chr';
    input.addEventListener('change', () => {
      const f = input.files?.[0];
      if (!f) return;
      void f.arrayBuffer().then((b) => {
        const ft = eyeOf(new Uint8Array(b));
        if (ft === null) this.d.ctx.status(TEXT.prefs.noCharacterFile(f.name), 'warning');
        else if (ft < PLAYER_EYES_FT[0] || ft > PLAYER_EYES_FT[1]) this.d.ctx.status(this.t.notAllowed, 'warning');
        else set(ft);
      }, () => this.d.ctx.status(TEXT.prefs.characterNotRead(f.name), 'warning'));
    });
    input.click();
  }
  private set(eyeFt: number, largest: number | null): void {
    void this.d.host().edit(this.t.label, [api.setPlayers(sizesFor(eyeFt, largest))]).then(() => this.show(), (e: unknown) => {
      this.d.ctx.status(e instanceof Error ? e.message : String(e), 'warning');
      this.show();
    });
  }
}
