// SPDX-License-Identifier: MIT
// The Platform tool, by ToolWith.platform: Box is dragged as a room is (hands/new-room.ts), By Corners is the outline tool, and Whole Floor reaches the walls all round at the height
// that is pointed at. Its top is what is drawn, inside the room that is pointed at (place-tool.ts landOn); outside of any room there is nothing to make.
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type RoomId } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import type { InteriorDeps, Px } from './deps';
import type { ActiveDrag, GripSource } from './drag';
import { INK, Sketchpad } from './draw';
import { showPointerHint } from './hands/line';
import { drawBox, NEW_ROOM_FT } from './hands/new-room';
import { LandMarks } from './land-aim';
import { OutlineTool } from './outline-tool';
import { hostAt, landOn, makePlatform, type Landing } from './place-tool';
import { largestSize } from './players';
import type { InteriorChange } from './state';
import { ToolForm } from './tool-form';
import type { InteriorTool } from './tools';

const T = TEXT.interior.platform;
/** How thick one is drawn: what the core makes it (rust/src/interior/hands/pieces.rs SLAB_FT). */
const SLAB_FT = 1;
/** A Whole Floor's own shape doesn't matter, only where it stands: the core draws it from wall to wall. */
const ANY_FT = 4;

/** Where a platform would stand: on what, and in which room. */
interface Place {
  readonly land: Landing;
  readonly room: RoomId | null;
}

class PlatformTool implements InteriorTool {
  readonly panel: HTMLElement;
  readonly grips?: GripSource;
  private readonly form: ToolForm;
  private readonly pad: Sketchpad;
  private readonly land: LandMarks;
  private last: Px | null = null;
  /** The view's edge says why nothing was drawn, until the pointer moves on. */
  private said = false;
  private making = false;

  constructor(private readonly d: InteriorDeps, private readonly kind: 'box' | 'floor') {
    const { buttons, kinds } = TEXT.interior.shelf;
    this.pad = new Sketchpad(d, 'whole floor');
    this.land = new LandMarks(d, 'where the platform lands', () => this.draw());
    this.form = new ToolForm(d, kind === 'box' ? buttons.platform : kinds.platform.floor);
    this.form.words(() => this.prompt());
    this.form.show();
    this.panel = this.form.element;
    if (kind === 'box') {
      this.grips = { first: true, takes: (px, how) => how?.rest === true || this.placeAt(px) !== null, start: (from) => this.start(from) };
    }
    this.last = d.ctx.view.pointer;
    this.draw();
  }

  prompt(): string {
    return this.kind === 'box' ? T.boxPrompt : T.floorPrompt;
  }
  hover(px: Px): void {
    this.last = px;
    this.draw();
  }
  left(): void {
    this.last = null;
    this.draw();
  }
  follows(): boolean {
    return true;
  }
  name(): string | null {
    return this.land.name;
  }
  click(px: Px): boolean {
    if (this.kind === 'box') this.says(TEXT.interior.hands.tooShort);
    else if (!this.making) this.wholeFloor(px);
    return true;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('floor') || what.has('design') || what.has('view')) this.draw();
  }
  dispose(): void {
    if (this.said) showPointerHint(this.d, null);
    this.land.dispose();
    this.pad.dispose();
    this.form.dispose();
  }

  // ------------------------------------------------------------------ where

  private placeAt(px: Px, typed: number | null = null): Place | null {
    const land = landOn(this.d, px, { middleFt: 0, typed });
    return land && { land, room: hostAt(this.d, px, land.height) };
  }
  /** The outline from wall to wall; null where there is none, and for a room that Drydock doesn't keep yet, which the core can't be asked about. */
  private ringAt({ land, room }: Place): readonly api.Vec3[] | null {
    const { design, companion } = this.d.host();
    if (room === null || !Object.hasOwn(companion.rooms?.rooms ?? {}, room)) return null;
    try {
      return api.wholeFloor(design, companion, roomRefOf(room), land.at);
    } catch (e) {
      console.warn('the outline of a whole floor could not be told', e);
      return null;
    }
  }
  private draw(): void {
    if (this.said) showPointerHint(this.d, null);
    this.said = false;
    const place = this.last && this.placeAt(this.last, this.land.typed);
    // A thing that is no room has none to stand in, but the key for the part behind may lead to one.
    if (!place || (place.room === null && !place.land.height.more)) this.land.clear();
    else this.land.ask(this.last!, place.land.height);
    const ring = (this.kind === 'floor' && place && this.ringAt(place)) || [];
    this.pad.lines(ring.length ? [{ points: [...ring, ring[0]!], color: INK.shape }] : []);
  }
  private says(why: string): void {
    this.d.ctx.status(why, 'warning');
    showPointerHint(this.d, why);
    this.said = true;
  }

  // ------------------------------------------------------------------ making one

  private wholeFloor(px: Px): void {
    const place = this.placeAt(px, this.land.typed);
    if (!place || place.room === null) return this.says(T.noRoom);
    const { land, room } = place;
    if (Object.hasOwn(this.d.host().companion.rooms?.rooms ?? {}, room) && !this.ringAt(place)) return this.says(T.noFloor);
    this.making = true;
    const shape: api.StarterShape = { starter: 'box', size: [ANY_FT, ANY_FT, this.highFt()], frame: land.on.frameAt(land.uv) };
    void makePlatform(this.d, shape, { in: room, whole: true }).finally(() => (this.making = false));
  }
  private start(from: Px): ActiveDrag | null {
    const place = this.placeAt(from, this.land.typed);
    if (!place || place.room === null) {
      this.says(T.noRoom);
      return null;
    }
    this.land.clear();
    return drawBox(this.d, from, place.land, {
      again: () => this.placeAt(from)?.land ?? null,
      highFt: -SLAB_FT,
      words: TEXT.interior.hands.newRoom,
      make: (box, on) => {
        // The key for the part behind may have led out of the room that it began in.
        const room = hostAt(this.d, from, on.height);
        if (room === null) this.says(T.noRoom);
        else void makePlatform(this.d, { ...box, size: [box.size[0], box.size[1], this.highFt()] }, { in: room });
      },
      says: (why) => this.says(why),
    });
  }
  /** How high its shape is sent: the core gives it its height, from its gravity and its room. */
  private highFt(): number {
    return NEW_ROOM_FT * largestSize(this.d);
  }
}

export function platformTool(d: InteriorDeps): InteriorTool {
  const kind = d.state.toolWith.platform ?? 'box';
  return kind === 'corners' ? new OutlineTool(d, 'platform') : new PlatformTool(d, kind);
}
