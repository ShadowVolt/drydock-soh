// SPDX-License-Identifier: MIT
// The item panel's Piece row (Systems S2 Task 3): with one turret selected in object mode, which piece G, R, S and the
// handles act on, Whole or one of the turret's four pieces (turret-piece.ts). Hidden otherwise.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { Selection } from './picking';
import { choosePiece, onPieceChoice, pieceNow, PIECE_CHOICES, turretOf, type PieceChoice } from './turret-piece';

export class PieceRow {
  readonly element: HTMLElement;
  private readonly buttons = new Map<PieceChoice, HTMLButtonElement>();
  private readonly off: () => void;

  constructor(private readonly selection: Selection, private readonly design: () => api.Design) {
    const t = TEXT.item.piece;
    this.element = document.createElement('div');
    this.element.className = 'item-group piece-row';
    this.element.dataset.group = 'piece';
    this.element.hidden = true;
    this.element.title = t.tip;
    const name = document.createElement('span');
    name.className = 'name';
    name.textContent = t.label;
    const choices = document.createElement('div');
    choices.className = 'piece-choices';
    for (const piece of PIECE_CHOICES) {
      const b = document.createElement('button');
      b.type = 'button';
      b.dataset.piece = piece;
      b.textContent = t[piece];
      b.title = t.pieceTip[piece];
      b.addEventListener('click', () => choosePiece(selection, piece));
      this.buttons.set(piece, b);
      choices.append(b);
    }
    this.element.append(name, choices);
    this.off = onPieceChoice(() => this.show(true));
  }

  dispose(): void {
    this.off();
    this.element.remove();
  }

  /** Shows the row for the selection as it is now (`on`: object mode); the chosen piece marked. */
  show(on: boolean): void {
    this.element.hidden = !on || turretOf(this.design(), this.selection.ids) === null;
    const now = pieceNow(this.selection);
    for (const [piece, b] of this.buttons) {
      b.classList.toggle('current', piece === now);
      b.setAttribute('aria-pressed', String(piece === now));
    }
  }
}
