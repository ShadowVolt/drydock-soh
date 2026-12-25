// SPDX-License-Identifier: MIT
// Copy and paste of parts in the registry (Ctrl+C, Ctrl+V, Ctrl+Shift+V and Edit › Copy, Paste and Paste as Plain
// Copy, in object mode). Copy puts a clip of the selected parts (core's clipOf, saved as design bytes) on the app
// clipboard main holds for every window (main/app-clipboard.ts); Paste reads it back, from whichever window copied
// it, and makes core's pasteParts with the clip's box center on this window's 3D cursor, as one undo step, the pasted
// parts selected. A copy adds no step. The actions are object mode's, so a text field (which asks the window's keys
// only) keeps its own Ctrl+C and Ctrl+V.
// In the prop library a copy of whole props pastes linked in a design (core's placeProps, with the ref main adds at
// paste); a copy of anything else there pastes plain with the reason, Paste as Plain Copy is always plain, and a paste
// into a library is plain, as props don't go inside props (prop library plan, Task 11).
//
// Prior art: Blender's Copy and Paste Objects (Ctrl+C, Ctrl+V in object mode), through a copy buffer any open Blender
// reads; the game's Edit › Copy and Paste; Blender's Paste with Link, and Unity's paste of a prefab instance, which
// stays an instance.
import * as api from '@drydock-soh/core/api';
import { designBytes, designFrom } from '../../shared/design-bytes';
import type { ClipData } from '../../shared/ipc';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import type { StatusFn } from '../status-message';
import { reportRefusal } from '../workspaces';
import type { ActionRegistry, Availability } from './registry';
import { onOwnSide } from '../view/made-parts';
import { partRows } from '../view/part-rows';

export interface ClipDeps {
  host(): Pick<DocumentHost, 'design' | 'companion' | 'cursor' | 'edit'>;
  /** The selected parts a copy takes: hidden, locked and those outside local view left out. */
  selected(): readonly number[];
  /** The line about the parts out of sight inside `ids` that a copy leaves out (ShownParts.watchLeft), or null. */
  left?(ids: readonly number[]): string | null;
  /** The open design's name, for the status line in the window that pastes. */
  name(): string;
  /** Whether the open design has changes not saved: a copy from an unsaved library says so when it pastes. */
  dirty(): boolean;
  /** Puts the clip on the app clipboard (window.drydock.clipCopy); false when main won't hold it. */
  copy(clip: ClipData): Promise<boolean>;
  /** The clip on the app clipboard (window.drydock.clipPaste), or null. */
  paste(): Promise<ClipData | null>;
  /** Whether the app clipboard holds a clip, as main last said (window.drydock.onClip): Paste is grayed without one. */
  hasClip(): boolean;
  /** Selects the pasted parts. */
  select(ids: readonly number[]): void;
  status: StatusFn;
  /** The user acted (Claude's marks go), as each view action counts. */
  acted?(): void;
}

/**
 * The whole props parts `ids` make up in library companion `c` (their keys, in the library's order), or why not:
 * 'none' when `c` holds no library; 'noProps' when none of them is in a prop; 'partial' when a prop is cut (`prop`
 * names the first) or some part is in no prop.
 */
export function wholeProps(c: api.Companion, ids: readonly number[]): { keys: string[] } | { why: 'none' | 'noProps' | 'partial'; prop?: string } {
  const lib = api.libraryOf(c);
  if (lib === null) return { why: 'none' };
  const want = new Set(ids);
  const keys = new Set<string>();
  let free = false;
  for (const id of want) {
    const owner = api.propOfPart(c, id);
    if (owner === null) free = true;
    else keys.add(owner.key);
  }
  const ordered = Object.keys(lib.props).filter((k) => keys.has(k));
  const cut = ordered.find((k) => Object.values(lib.props[k]!.members).some((id) => !want.has(id)));
  if (cut !== undefined) return { why: 'partial', prop: lib.props[cut]!.name };
  if (!ordered.length) return { why: 'noProps' };
  if (free) return { why: 'partial' };
  return { keys: ordered };
}

/**
 * A clip of the parts `ids` of `d` (its companion `c`): core's clipOf as design bytes, how many parts it holds, and the
 * design's name. From a prop library, a selection of whole props also carries their keys, the library's companion and
 * whether the library tab was unsaved (`dirty`), to paste linked; any other selection there carries the prop it cut
 * (`partial`), for the paste to say why it is plain.
 */
export function copyClip(d: api.Design, c: api.Companion, ids: readonly number[], name: string, dirty: boolean): ClipData {
  const clip = api.clipOf(d, ids);
  const game = api.gameTexturesOf(d, c);
  const sheets = api.clipSheets(d, c, ids);
  const plain: ClipData = { bytes: designBytes(clip), parts: partRows(clip).length, from: name, ...(game === null ? {} : { game }), ...(sheets === null ? {} : { sheets }) };
  const whole = wholeProps(c, ids);
  if ('keys' in whole) return { ...plain, props: { keys: whole.keys, companion: api.writeCompanion(c), dirty } };
  if (whole.why === 'noProps') return { ...plain, partial: { prop: null, noProps: true } };
  return whole.why === 'partial' ? { ...plain, partial: { prop: whole.prop ?? null } } : plain;
}

/**
 * The paste of `clip` into the design `here` with the clip's box center on `cursor`. A clip of whole props with a ref
 * from main pastes linked (core's placeProps, the clip's design standing in for the library's parts), unless `plain`
 * (Paste as Plain Copy) or `here` is a prop library; every prop moves by the one matrix Paste would use, and its room
 * parts take the room core's placedRooms finds (the room holding each prop's middle; a door prop the rooms on its two sides). Anything else is core's pasteParts.
 * `note` says why a library clip pasted plain, or what to know about a linked paste; null when there is nothing to say.
 */
export function pasteEdit(clip: ClipData, cursor: api.Vec3, here: { readonly design: api.Design; readonly companion: api.Companion }, plain: boolean): { edit: api.Edit; note: string | null } {
  const loaded = designFrom(clip.bytes);
  const c = api.clipCenter(loaded);
  const move = api.translation([cursor[0] - c[0], cursor[1] - c[1], cursor[2] - c[2]]);
  const props = clip.props;
  if (plain) return { edit: api.pasteParts(loaded, move, clip.game, clip.sheets), note: null };
  if (props?.ref === undefined) {
    const cut = clip.partial;
    const why = cut ? (cut.noProps ? TEXT.clip.noPropsCopied : TEXT.clip.notWholeProps(cut.prop)) : (clip.plainWhy ?? null);
    return { edit: api.pasteParts(loaded, move, clip.game, clip.sheets), note: why };
  }
  if (api.libraryOf(here.companion) !== null) return { edit: api.pasteParts(loaded, move, clip.game, clip.sheets), note: TEXT.clip.plainInLibrary };
  const companion = api.readCompanion(props.companion).companion;
  const lib: api.LibraryInput = { design: loaded, companion, path: props.ref };
  const defs = api.libraryOf(companion)?.props ?? {};
  const placements = props.keys.map((key): api.PropPlacement => {
    const matrix = api.multiply(move, defs[key]?.frame ?? api.identity());
    // The rooms every way of placing gives (core's placedRooms); core's refusal (a prop the clip's library lacks, a door
    // it can't move) is the paste's, in its words. A side with no room keeps the library's group, with core's note.
    const rooms = api.placedRooms(here.design, lib, key, matrix, here.companion);
    return { prop: key, matrix, roomGroup: rooms.room, backGroup: rooms.back };
  });
  const notes = [props.dirty ? TEXT.clip.libraryUnsaved : null, props.note ?? null].filter((n): n is string => n !== null);
  return { edit: api.placeProps(lib, placements, true), note: notes.length ? notes.join(' ') : null };
}

/** Registers object.copy, object.paste and object.pastePlain for object mode. The answer takes them out again. */
export function registerClipActions(r: ActionRegistry, d: ClipDeps): () => void {
  const copy = async (): Promise<void> => {
    d.acted?.();
    const ids = d.selected();
    if (!ids.length) return d.status(TEXT.menu.needsParts, 'problem');
    let clip: ClipData;
    try {
      const host = d.host();
      clip = copyClip(host.design, host.companion, ids, d.name(), d.dirty());
    } catch (err) {
      return reportRefusal(err, d.status);
    }
    if (!(await d.copy(clip))) return d.status(TEXT.clip.tooBig, 'problem');
    d.status([TEXT.clip.copied(clip.parts), d.left?.(ids)].filter(Boolean).join(' '), 'note');
  };

  // `plain`: Paste as Plain Copy, which never links a library's props.
  const paste = async (plain: boolean): Promise<void> => {
    d.acted?.();
    const clip = await d.paste();
    if (clip === null) return d.status(TEXT.clip.empty, 'problem');
    const host = d.host();
    let change: api.ChangeEvent | null;
    let ours: string | null;
    try {
      const made = pasteEdit(clip, host.cursor, host, plain);
      ours = made.note;
      change = await host.edit(TEXT.clip.step(clip.parts), [made.edit]);
    } catch (err) {
      return reportRefusal(err, d.status); // core's words: no room in the palette, past the part limit, a clip it can't read
    }
    if (change === null || change.kind === 'companion') return;
    // The parts added, and a captain's berth or headlight bulb the design had, which the pasted one updated.
    const ids = onOwnSide(change, [...(change.added ?? []), ...(change.changed ?? [])]);
    const notes = change.notes ?? [];
    // Core left every part out (a berth onto the design's hidden or locked one): its reason, and no step.
    if (!ids.length) return d.status(TEXT.clip.nothingPasted(notes.join('; ')), 'warning', notes.join('; '));
    d.select(ids);
    const warned = (change.warnings ?? []).length > 0;
    const said = notes.join('; ');
    const line = notes.length ? TEXT.clip.pastedWith(ids.length, clip.from, said) : TEXT.clip.pasted(ids.length, clip.from);
    // Why a library's props pasted plain, or what to know about linked ones, after core's line.
    const full = ours === null ? line : `${line} ${ours}`;
    const title = [said, ours ?? ''].filter(Boolean).join(' ');
    d.status(full, warned ? 'warning' : 'note', ...(title ? [title] : []));
  };

  // Copy needs a part, Paste a clip.
  const copyAvailable = (): Availability => (d.selected().length ? true : TEXT.menu.needsParts);
  const pasteAvailable = (): Availability => (d.hasClip() ? true : TEXT.clip.empty);
  const offs = [
    r.register('object.copy', { available: copyAvailable, run: copy }, 'object'),
    r.register('object.paste', { available: pasteAvailable, run: () => paste(false), repeatable: true }, 'object'),
    r.register('object.pastePlain', { available: pasteAvailable, run: () => paste(true), repeatable: true }, 'object'),
  ];
  return () => offs.forEach((off) => off());
}
