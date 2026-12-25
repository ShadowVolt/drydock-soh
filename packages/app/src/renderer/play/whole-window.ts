// SPDX-License-Identifier: MIT
// The 3D view over the whole page while Play runs. **Nothing is taken down and nothing is laid out anew:** the rest of the page keeps its
// place and is only not seen (index.html, body[data-whole]), so the tab, an open tool, each list's scroll and the columns' widths are there
// again by themselves. The view follows its new size as it follows any other, and draws in the same picture (ViewPane.layout), so nothing flashes.
//
// The guide panel can be called over the running ship; it has its column then, and the view the rest.
export class WholeWindow {
  /** Who had the keys before, to have them again. */
  private had: HTMLElement | null = null;
  private note: HTMLElement | null = null;

  /** `view`: the view's element, which holds the note. */
  constructor(private readonly view: HTMLElement) {}

  get on(): boolean {
    return document.body.dataset.whole !== undefined;
  }

  /** Again while it is on: nothing. */
  begin(): void {
    if (this.on) return;
    this.had = document.activeElement instanceof HTMLElement && document.activeElement !== document.body ? document.activeElement : null;
    document.body.dataset.whole = '';
  }

  end(): void {
    this.say('');
    if (!this.on) return;
    delete document.body.dataset.whole;
    this.guide(false);
    this.keys(false);
    const had = this.had;
    this.had = null;
    if (had?.isConnected) had.focus({ preventScroll: true });
  }

  /** Shows the guide panel beside the ship, or not. */
  guide(on: boolean): void {
    if (on) document.body.dataset.wholeGuide = '';
    else delete document.body.dataset.wholeGuide;
  }

  /** Shows the list of keys over the ship, or not. */
  keys(on: boolean): void {
    if (on) document.body.dataset.wholeKeys = '';
    else delete document.body.dataset.wholeKeys;
  }

  get guided(): boolean {
    return document.body.dataset.wholeGuide !== undefined;
  }

  /** The one line that stands over the view while the status bar is out of sight; '' takes it off. */
  say(text: string): void {
    if (text === '') {
      this.note?.remove();
      this.note = null;
      return;
    }
    if (!this.note) {
      this.note = document.createElement('p');
      this.note.className = 'play-note';
      this.note.setAttribute('role', 'status');
      this.view.append(this.note);
    }
    this.note.textContent = text;
  }
}
