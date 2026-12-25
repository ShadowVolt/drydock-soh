// SPDX-License-Identifier: MIT
// The pane's two rows over the picture. The first names the open texture, says what it is and has the switches of the stage the
// pane is in; the second says what to do next while one looks, and holds the UV commands while one edits. The Options menu
// has what is set once in a while. The settings themselves are the editor's (uv-editor.ts).
import * as api from '@drydock-soh/core/api';
import { withKeys, type ActionId } from '../../../shared/keys';
import { TEXT } from '../../../shared/text';
import { icon } from '../../icons';
import type { MenuChoice } from '../../model/edit-menus';
import type { WorkspaceContext } from '../../workspaces';
import type { Stage, UvEditor, UvEditorOptions, UvMode } from '../uv-editor';

type Px = readonly [number, number];
type UvCommand = 'unwrap' | 'seams' | 'pack' | 'weld' | 'snap' | 'align' | 'pin' | 'unpin';

/** The systems the Effects layer's menu lists, as the finish panel's System row has them. */
const SYSTEMS: readonly api.SystemName[] = ['ftl', 'lifeSupport', 'maneuver', 'powerPlant', 'sensor', 'shield', 'transporter', 'weapon', 'capacitor'];

/** What the two rows say of the texture and the stage. */
export interface HeadWords {
  readonly name: string;
  readonly kind: string;
  /** What to do next; '' while faces are laid. */
  readonly say: string;
}

/** What the editor's own state gives the rows. */
export interface HeadState extends HeadWords {
  readonly stage: Stage;
  /** The system the faces shown are tied to, while the effect is laid out; null while the texture is. */
  readonly effect: string | null;
  /** The texture is a trim sheet, so that Strips can be turned. */
  readonly sheet: boolean;
  /** The strips stand beside the picture: it then repeats by itself, or not at all. */
  readonly beside: boolean;
  /** Edit Strips' own part of each row, while it is on. */
  readonly edits: { readonly bar: HTMLElement; readonly say: HTMLElement } | null;
}

export type OptionId = 'sync' | 'lines' | 'repeat' | 'states' | 'effect';

/** The Options menu's entries, ticked as they are now. */
export function optionChoices(e: Pick<UvEditor, 'sync' | 'lines' | 'repeat' | 'sameInAllStates' | 'layer'>): MenuChoice<OptionId>[] {
  const t = TEXT.surface.pane.option;
  const u = TEXT.surface.uv;
  const entry = (id: OptionId, tip: string, on: boolean, separator = false): MenuChoice<OptionId> => ({ id, label: t[id], enabled: true, tip, current: on, ...(separator ? { separator } : {}) });
  return [
    entry('sync', u.syncTip, e.sync),
    entry('lines', u.linesTip, e.lines),
    entry('repeat', u.repeatTip, e.repeat),
    entry('states', u.sameInAllStatesTip, e.sameInAllStates),
    entry('effect', u.layerTip, e.layer === 'effect', true),
  ];
}

export class PaneHead {
  /** The first row: the name, what it is, the switches. */
  readonly first = document.createElement('div');
  /** The second: one line, or the commands. */
  readonly second = document.createElement('div');
  private readonly name = document.createElement('span');
  private readonly kind = document.createElement('span');
  private readonly say = document.createElement('span');
  private readonly modes = document.createElement('div');
  private readonly effect = document.createElement('select');
  private readonly toggles: Record<'strips' | 'faces' | 'repeat' | 'pan', HTMLButtonElement>;
  private readonly layout: HTMLButtonElement | null;
  private readonly options: HTMLButtonElement;
  private readonly commands: HTMLButtonElement[];
  /** Where Edit Strips' own parts stand. */
  private readonly bar = document.createElement('div');
  private readonly line = document.createElement('div');

  constructor(private readonly ctx: WorkspaceContext, private readonly editor: UvEditor, o: Pick<UvEditorOptions, 'picker' | 'commands' | 'saveLayout'>) {
    const u = TEXT.surface.uv;
    const t = TEXT.surface.pane;
    this.first.className = 'uv-strip pane-first';
    this.second.className = 'uv-strip uv-commands pane-second';
    this.second.setAttribute('role', 'toolbar');
    this.second.setAttribute('aria-label', u.commands.label);
    this.name.className = 'pane-name';
    this.kind.className = 'pane-kind';
    this.say.className = 'pane-say';
    this.bar.className = 'pane-bar';
    this.line.className = 'pane-line';
    this.modes.className = 'seg';
    this.modes.setAttribute('role', 'group');
    this.modes.setAttribute('aria-label', u.modes.corners);
    for (const mode of ['corners', 'edges', 'islands'] as const satisfies readonly UvMode[]) {
      const b = this.button(u.modes[mode], () => (editor.mode = mode));
      b.dataset.mode = mode;
      this.modes.append(b);
    }
    this.effect.dataset.field = 'effect';
    this.effect.title = u.effectTip;
    for (const [v, text] of [['none', u.noEffect], ...SYSTEMS.map((s): [string, string] => [s, TEXT.surface.systems[s]])] as [string, string][]) this.effect.append(new Option(text, v));
    this.effect.addEventListener('change', () => void editor.setEffect(this.effect.value === 'none' ? null : (this.effect.value as api.SystemName)));
    const toggle = (name: string, text: string, tip: string, turn: () => void): HTMLButtonElement => {
      const b = this.button(text, turn);
      b.title = tip;
      b.dataset.toggle = name;
      return b;
    };
    this.toggles = {
      strips: toggle('strips', t.strips, t.stripsTip, () => (editor.strips = !editor.strips)),
      faces: toggle('faces', t.faces, t.facesTip, () => (editor.faces = !editor.faces)),
      repeat: toggle('repeat', u.repeat, u.repeatTip, () => (editor.repeat = !editor.repeat)),
      pan: toggle('pan', '', '', () => (editor.panTool = !editor.panTool)),
    };
    this.toggles.pan.setAttribute('aria-label', u.pan);
    this.toggles.pan.append(icon('hand'));
    this.layout = o.saveLayout ? this.menuButton(TEXT.surface.layers.uvMenu.button, (at) => editor.openLayout(at), 'image') : null;
    if (this.layout) {
      this.layout.dataset.action = 'layout';
      this.layout.title = TEXT.surface.layers.uvMenu.tip;
    }
    this.options = this.menuButton(t.options, (at) => editor.openOptions(at));
    this.options.dataset.action = 'options';
    this.options.title = t.optionsTip;
    this.first.append(this.name, this.kind, this.modes, this.effect, this.toggles.strips, this.toggles.faces, this.toggles.repeat, this.toggles.pan, ...(this.layout ? [this.layout] : []), this.options, this.bar);
    this.commands = o.commands ? this.commandRow(o.commands) : [];
    // The picker is first, as the other tabs have no list of textures.
    this.second.append(...(o.picker ? [o.picker] : []), this.say, ...this.commands, this.line);
  }

  /** Shows the stage and the settings as they are now. */
  refresh(s: HeadState): void {
    const { editor } = this;
    const editing = s.stage === 'editing';
    const looking = s.stage === 'looking';
    this.name.textContent = this.name.title = s.name;
    this.kind.textContent = this.kind.title = s.kind;
    this.say.textContent = this.say.title = s.say;
    const map = this.ctx.keymap();
    const show = (e: HTMLElement | null, on: boolean): void => {
      if (e) e.hidden = !on;
    };
    show(this.kind, s.stage !== 'strips');
    show(this.modes, editing);
    show(this.effect, editing && s.effect !== null);
    show(this.toggles.strips, s.sheet && s.stage !== 'strips' && s.effect === null);
    show(this.toggles.faces, looking && s.name !== '');
    show(this.toggles.repeat, looking && !s.beside && s.name !== '');
    show(this.layout, s.stage !== 'strips');
    show(this.options, editing);
    show(this.bar, s.edits !== null);
    show(this.say, looking);
    for (const b of this.commands) show(b, editing);
    show(this.line, s.edits !== null);
    if (s.edits && s.edits.bar.parentElement !== this.bar) {
      this.bar.replaceChildren(s.edits.bar);
      this.line.replaceChildren(s.edits.say);
    }
    this.effect.value = s.effect ?? 'none';
    for (const b of this.modes.querySelectorAll<HTMLElement>('[data-mode]')) {
      const on = b.dataset.mode === editor.mode;
      b.classList.toggle('on', on);
      b.setAttribute('aria-pressed', String(on));
      b.title = withKeys(TEXT.surface.uv.modeTip, map);
    }
    const on = { strips: editor.strips, faces: editor.faces, repeat: editor.repeat, pan: editor.panTool };
    for (const [name, b] of Object.entries(this.toggles) as [keyof typeof on, HTMLButtonElement][]) {
      b.classList.toggle('on', on[name]);
      b.setAttribute('aria-pressed', String(on[name]));
    }
    this.toggles.pan.title = this.panTip();
    const c = TEXT.surface.uv.commands;
    for (const b of this.commands) b.title = withKeys(c[`${b.dataset.command as UvCommand}Tip`], map);
  }

  dispose(): void {
    this.first.remove();
    this.second.remove();
  }

  /** The Pan button's tip: its own use, then the other ways to pan with the keys and buttons bound now. */
  private panTip(): string {
    const u = TEXT.surface.uv, map = this.ctx.keymap();
    const bound = (a: ActionId): boolean => map.some((b) => b.action === a && b.chords.length > 0);
    const ways = [
      ...(bound('uv.pan') ? [u.panHold(withKeys('{key:uv.pan}', map))] : []),
      ...(['nav.orbit', 'nav.pan'] as const).filter(bound).map((a) => withKeys(`{drag:${a}}`, map)),
      ...(this.ctx.emulate() ? [u.panEmulate] : []),
    ];
    return u.panTip(ways.join(u.panJoin));
  }

  private button(text: string, run: () => void): HTMLButtonElement {
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = text;
    b.addEventListener('click', run);
    return b;
  }

  /** A button that opens a menu under itself, whose place it gives in pixels of the editor. */
  private menuButton(text: string, run: (at: Px) => void, picture?: 'image', menu = true): HTMLButtonElement {
    const b = document.createElement('button');
    b.type = 'button';
    b.append(...(picture ? [icon(picture)] : []), Object.assign(document.createElement('span'), { className: 'label', textContent: text }), ...(menu ? [icon('chevron-down')] : []));
    if (menu) b.setAttribute('aria-haspopup', 'menu');
    b.addEventListener('mousedown', (e) => e.preventDefault());
    b.addEventListener('click', () => {
      const box = this.editor.element.getBoundingClientRect(), at = b.getBoundingClientRect();
      run([Math.max(0, at.left - box.left), at.bottom - box.top]);
    });
    return b;
  }

  /** The UV commands, each with its menu where it has one. */
  private commandRow(does: NonNullable<UvEditorOptions['commands']>): HTMLButtonElement[] {
    const { editor } = this;
    const make = (name: UvCommand, run: (at: Px) => void, menu = true): HTMLButtonElement => {
      const b = this.menuButton(TEXT.surface.uv.commands[name], run, undefined, menu);
      b.dataset.command = name;
      return b;
    };
    return [
      make('unwrap', (at) => does.unwrap(at)),
      make('seams', (at) => does.seams(at)),
      make('pack', (at) => does.pack(at), false),
      make('weld', (at) => editor.openMenu('weld', at)),
      make('snap', (at) => editor.openMenu('snap', at)),
      make('align', (at) => editor.openMenu('uv', at)),
      make('pin', () => void editor.pin(true), false),
      make('unpin', () => void editor.pin(false), false),
    ];
  }
}
