// SPDX-License-Identifier: MIT
// The question page (question.html): one question main asks over a window, drawn in the app's colors (Task 12). Main
// calls show(question) once the page has loaded, then waits on answer(), which settles with the index of the button
// pressed (main/question-overlay.ts). The keys are the native box's (shared/question.ts questionKey): Esc the cancel
// button, Enter the focused one, Tab round the buttons, access keys. The focus never leaves the buttons while it asks.
// Every text is set as textContent: nothing is parsed as HTML.
import { accessKeyOf, questionKey, type Question } from '../shared/question';
import { TEXT } from '../shared/text';

declare global {
  interface Window {
    drydockQuestion: { show(q: Question): boolean; answer(): Promise<number>; asked(): Question | null };
  }
}

const $ = (id: string): HTMLElement => document.getElementById(id)!;
const dialog = $('question');
const buttonsEl = $('buttons');

let question: Question | null = null;
let buttons: HTMLButtonElement[] = [];
let settle: ((n: number) => void) | null = null;
const answered = new Promise<number>((done) => (settle = done));

/** Answers once: the first button pressed or key that picks is the answer. */
function pick(n: number): void {
  const done = settle;
  settle = null;
  done?.(n);
}

/** A button's label with its access key underlined, if it has one. */
function label(text: string): (Node | string)[] {
  const k = accessKeyOf(text);
  if (k.at < 0) return [k.text];
  const u = document.createElement('u');
  u.textContent = k.text[k.at]!;
  return [k.text.slice(0, k.at), u, k.text.slice(k.at + 1)];
}

function show(q: Question): boolean {
  question = q;
  dialog.dataset.type = q.type;
  dialog.toggleAttribute('data-claude', q.title === TEXT.claude.asks);
  $('title').textContent = q.title ?? '';
  $('title').hidden = q.title === undefined;
  $('message').textContent = q.message;
  const detail = $('detail');
  detail.textContent = q.detail ?? '';
  detail.hidden = q.detail === undefined;
  // Described by its detail, when it has one.
  if (q.detail === undefined) dialog.removeAttribute('aria-describedby');
  else dialog.setAttribute('aria-describedby', 'detail');
  buttons = q.buttons.map((text, i) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.dataset.index = String(i);
    if (i === q.defaultId) b.classList.add('default');
    b.append(...label(text));
    b.addEventListener('click', () => pick(i));
    return b;
  });
  buttonsEl.replaceChildren(...buttons);
  dialog.hidden = false;
  document.body.dataset.state = 'asking';
  buttons[q.defaultId]?.focus();
  return true;
}

// The keys, caught before anything else on the page sees them; every key is the dialog's while it asks (so none
// reaches the window's menu), but Space, which the focused button presses as a click. A held key's repeats do nothing
// (questionKey), so the Enter or Esc that raised the question can't answer it.
document.addEventListener(
  'keydown',
  (e) => {
    if (!question) return;
    const at = buttons.indexOf(document.activeElement as HTMLButtonElement);
    const move = questionKey(e, question, at);
    if (move === null) {
      if (e.key !== ' ') e.preventDefault();
      return;
    }
    e.preventDefault();
    if ('pick' in move) pick(move.pick);
    else buttons[move.focus]?.focus();
  },
  true,
);
// A click on the backdrop or the message keeps the focus on the buttons; the detail's text can still be selected
// (Enter and Tab work from there as from no button).
document.addEventListener('mousedown', (e) => {
  const t = e.target instanceof Element ? e.target : null;
  if (t?.closest('button, #detail')) return;
  e.preventDefault();
});
// The focus never leaves the buttons: anything else that takes it gives it to the default button.
document.addEventListener('focusin', (e) => {
  if (question && !(e.target instanceof HTMLButtonElement)) buttons[question.defaultId]?.focus();
});

// asked: the question shown (null before), for main's smoke test to read what it is answering.
window.drydockQuestion = { show, answer: () => answered, asked: () => question };
