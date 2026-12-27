// SPDX-License-Identifier: MIT
// Who the ship is for, in the right column while nothing is picked: the eye height of its players and of the largest of them, typed or read from a character file of the game's. It is
// kept with the ship, with the largest one's middle where a file tells it; the file isn't.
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

/** How tall a character of the game's is: its eyes and its middle over the floor. */
export interface Body {
  readonly eyeFt: number;
  readonly middleFt: number;
}

/** The body of the character in a file; null for a file that has none. */
export function bodyOf(file: Uint8Array): Body | null {
  if (file.length > MOST_BYTES) return null;
  try {
    const { eyeFt, middleFt } = op('preview.character', { file });
    return { eyeFt, middleFt };
  } catch {
    return null;
  }
}

/**
 * The sizes as the edit takes them: nothing for a human, and the largest only where they are larger. `read`: the body from a character file, if one of the two is that. Its middle goes
 * along only where it is the largest player's.
 */
export function sizesFor(eyeFt: number, largest: number | null, read: Body | null = null): api.PlayerSizes {
  const larger = largest !== null && largest > eyeFt + 1e-4;
  const itsMiddle = read !== null && near(read.eyeFt, larger ? largest : eyeFt);
  return { ...(near(eyeFt, HUMAN_EYE_FT) ? {} : { eyeFt }), ...(larger ? { largestEyeFt: largest } : {}), ...(itsMiddle ? { largestMiddleFt: read.middleFt } : {}) };
}

export class PlayerSizePanel {
  readonly element = el('div', 'player-size');
  private readonly t = TEXT.interior.players;
  private readonly eye = this.field(this.t.eye, this.t.eyeTip, (ft, read) => this.set(ft, this.largestNow, read));
  private readonly largest = this.field(this.t.largest, this.t.largestTip, (ft, read) => this.set(this.eyeNow, ft, read));
  private readonly human = button(this.t.human, () => this.set(HUMAN_EYE_FT, null));

  constructor(private readonly d: InteriorDeps) {
    this.element.append(el('div', 'tool-title', this.t.title), form(this.eye, this.largest, this.human));
  }

  private field(label: string, tip: string, set: (ft: number, read?: Body) => void): ReturnType<typeof lengthField> {
    const f = lengthField(() => this.d.ctx.units(), label, (ft) => set(ft), { tip, least: PLAYER_EYES_FT[0], most: PLAYER_EYES_FT[1] });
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
  private read(set: (ft: number, read: Body) => void): void {
    const input = el('input');
    input.type = 'file';
    input.accept = '.chr';
    input.addEventListener('change', () => {
      const f = input.files?.[0];
      if (!f) return;
      void f.arrayBuffer().then((b) => {
        const body = bodyOf(new Uint8Array(b));
        if (body === null) this.d.ctx.status(TEXT.prefs.noCharacterFile(f.name), 'warning');
        else if (body.eyeFt < PLAYER_EYES_FT[0] || body.eyeFt > PLAYER_EYES_FT[1]) this.d.ctx.status(this.t.notAllowed, 'warning');
        else set(body.eyeFt, body);
      }, () => this.d.ctx.status(TEXT.prefs.characterNotRead(f.name), 'warning'));
    });
    input.click();
  }
  private set(eyeFt: number, largest: number | null, read: Body | null = null): void {
    void this.d.host().edit(this.t.label, [api.setPlayers(sizesFor(eyeFt, largest, read))]).then(() => this.show(), (e: unknown) => {
      this.d.ctx.status(e instanceof Error ? e.message : String(e), 'warning');
      this.show();
    });
  }
}
