// SPDX-License-Identifier: MIT
// The UV editor's canvas (Surface B Task 4, design 2026-12-14 §4.1): a WebGL renderer and orthographic camera of its
// own, apart from the 3D view's. The texture is a quad over UV 0 to 1 (v up, as the game's Texture Wrapper draws it:
// TextureCoordToPixel, OpenShoresMain@1c4a45c src/lib/designer/core/audesignertexturewrap.cpp:680-685), with nearest
// filtering once zoomed past one texel a screen pixel; a sheet piece's rect shows undimmed and the rest of the sheet
// dimmed. With Repeat on, one quad follows the camera's bounds with its texture coordinates equal to the UV position, so
// the texture's own wrap (repeating, or clamped one way as the game's rule sets it) fills the whole pane at any pan and
// zoom, as the game samples it, in one draw; the image itself keeps a thin outline and its copies are a little dimmer
// (the Wrapper frames repeats with eight tiles round the image, :487-506, which a long sheet outgrows). One texel shows as a
// square whatever the image's shape, so across and up have their own px per UV. What is drawn over it is uv-lines.ts's:
// each line once, island edges strong, inner edges and dots faint where they crowd; the island under the pointer and a
// pick smaller than everything bright over the rest. The wheel zooms at the pointer and a middle drag pans. It draws
// only when something changed, never on the 3D view's frames.
//
// Beside a sheet's strips (surface/pane) the picture stands at a place of its own at the left of the pane, whichever whole
// sheet the faces begin on, and repeats to its sides alone (`standAt`, Repeat 'along'); `setTrace` draws faces over it faintly.
//
// Prior art: image editors and map viewers (zoom about the pointer, pan by drag, nearest texels when magnified); the
// pitfalls the plan names: a second WebGL context left alive (dispose drops the renderer and its GPU objects) and a
// redraw every frame (one draw per change, scheduled once).
import * as THREE from 'three';
import { Crowding, crowdShare, FEW_DOTS, linesOf, type UvLines } from './uv-lines';
import type { UvScreen, UvView } from './uv-pick';
import { VIEW_COLOURS } from '../theme';

const rgb = (hex: number): readonly [number, number, number] => new THREE.Color(hex).toArray() as [number, number, number];
/** Corner colors: picked, and pinned (the pin's red, as render_u_v's UV_PIN) (theme.ts). */
export const UV_CORNER_PICKED = rgb(VIEW_COLOURS.uvCornerPicked);
export const UV_CORNER_PINNED = rgb(VIEW_COLOURS.uvCornerPinned);
/** Line colors: an inner edge, an island's edge, and the island under the pointer. */
const FACE_EDGE = rgb(VIEW_COLOURS.uvFaceEdge);
const ISLAND_EDGE = rgb(VIEW_COLOURS.uvIslandEdge);
const HOVERED = rgb(VIEW_COLOURS.uvHovered);
/** How much of an inner edge shows where nothing crowds it, and how much of everything while something else stands out. */
export const INNER_SHARE = 0.4;
export const REST_SHARE = 0.35;
/** The least an island edge shows where edges crowd: it eases to this, and never goes. */
export const RIM_LEAST = 0.35;
/** The room, px on screen, a dot that stands for a pick whose lines all crowd away keeps to itself. */
const STAND_IN_PX = 24;
/** A line or dot fainter than this isn't sent to the GPU. */
const UNSEEN = 0.02;
/** How much of a sheet's color shows outside the piece the faces use. */
const DIM_OPACITY = 0.65;
/** How strong the faint lines of `setTrace` are when it isn't said. */
const TRACE_SHARE = 0.38;
/** The most textures the canvas keeps its own copy of (an effect's frames, as Play runs through them). */
const MAX_COPIES = 8;
/** How much dimmer the copies of the image are than the image itself (Repeat on). */
const COPY_DIM_OPACITY = 0.3;
/** The zoom's bounds, px the image's longer side. */
const MIN_PX_PER_UV = 16;
const MAX_PX_PER_UV = 65536;

/** What the canvas draws with: a WebGLRenderer, or a test's stand-in. */
export interface CanvasRenderer {
  readonly domElement: HTMLElement;
  setSize(w: number, h: number, style?: boolean): void;
  setPixelRatio?(r: number): void;
  render(scene: THREE.Scene, camera: THREE.Camera): void;
  dispose(): void;
}

/** The background: the texture (null: plain), its size in px, and a sheet piece's rect in UV [u0, v0, u1, v1]. */
export interface UvBackground {
  texture: THREE.Texture | null;
  size: readonly [number, number];
  rect: readonly [number, number, number, number] | null;
  /** For a texture drawn on in place (the Source view's): another number sends its pixels to the card again. */
  version?: number;
}

export interface UvCanvasOptions {
  /** The renderer, made once; a WebGLRenderer on its own canvas by default. */
  renderer?: () => CanvasRenderer;
  /** Runs `fn` before the next paint (requestAnimationFrame by default). */
  schedule?: (fn: () => void) => void;
  /** Told after each draw. */
  drawn?: () => void;
}

/** A mesh of `n` quads (six vertices each) whose texture coordinates equal their positions; set with `setQuads`. */
function quads(n: number, mat: THREE.Material): THREE.Mesh {
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(new Float32Array(n * 18), 3));
  g.setAttribute('uv', new THREE.Float32BufferAttribute(new Float32Array(n * 12), 2));
  const m = new THREE.Mesh(g, mat);
  m.frustumCulled = false;
  return m;
}

/** Puts the boxes [x0, y0, x1, y1] into a mesh made by `quads` at depth `z`; a box with no area draws nothing. */
function setQuads(m: THREE.Mesh, boxes: readonly (readonly [number, number, number, number])[], z: number): void {
  const p = m.geometry.getAttribute('position') as THREE.BufferAttribute, t = m.geometry.getAttribute('uv') as THREE.BufferAttribute;
  boxes.forEach(([x0, y0, x1, y1], k) => {
    const live = x1 > x0 && y1 > y0;
    const c: [number, number][] = live ? [[x0, y0], [x1, y0], [x1, y1], [x0, y0], [x1, y1], [x0, y1]] : Array.from({ length: 6 }, () => [x0, y0] as [number, number]);
    c.forEach(([x, y], i) => {
      p.setXYZ(k * 6 + i, x, y, z);
      t.setXY(k * 6 + i, x, y);
    });
  });
  p.needsUpdate = true;
  t.needsUpdate = true;
}

/** The sheet's mask, one texel per sheet texel: 255 outside the piece `rect` (UV), 0 inside. Both channels, so alphaMap reads it. */
function pieceMask(size: readonly [number, number], rect: readonly [number, number, number, number]): THREE.DataTexture {
  const w = Math.max(1, Math.round(size[0])), h = Math.max(1, Math.round(size[1]));
  const x0 = Math.round(rect[0] * w), x1 = Math.round(rect[2] * w), y0 = Math.round(rect[1] * h), y1 = Math.round(rect[3] * h);
  const data = new Uint8Array(w * h * 2).fill(255);
  for (let y = Math.max(0, y0); y < Math.min(h, y1); y++) for (let x = Math.max(0, x0); x < Math.min(w, x1); x++) data[(y * w + x) * 2] = data[(y * w + x) * 2 + 1] = 0;
  const t = new THREE.DataTexture(data, w, h, THREE.RGFormat, THREE.UnsignedByteType);
  t.wrapS = t.wrapT = THREE.RepeatWrapping;
  t.generateMipmaps = true;
  t.minFilter = THREE.LinearMipmapLinearFilter;
  t.magFilter = THREE.NearestFilter;
  t.needsUpdate = true;
  return t;
}

/**
 * An empty set of lines, each end with its own color and strength. With `once`, a pixel takes the first line drawn there
 * and no other (the lines lie at one depth), so faint lines crossing one another never add up to a solid block.
 */
function lineSet(once = false): THREE.LineSegments {
  return new THREE.LineSegments(new THREE.BufferGeometry(), new THREE.LineBasicMaterial({ vertexColors: true, transparent: true, depthTest: once, depthWrite: once, depthFunc: THREE.LessDepth }));
}

/** New places and colors (with their strength) for a set of lines or dots, the old ones dropped from the GPU. */
function replace(o: THREE.LineSegments | THREE.Points, at: ArrayLike<number>, cols: ArrayLike<number>): void {
  o.geometry.dispose();
  o.geometry = new THREE.BufferGeometry();
  o.geometry.setAttribute('position', new THREE.Float32BufferAttribute(at, 3));
  o.geometry.setAttribute('color', new THREE.Float32BufferAttribute(cols, 4));
  o.frustumCulled = false;
  o.visible = at.length > 0;
}

/** The faces shown: their lines, how those crowd, and which lines and spots are picked, pinned or dim. */
interface Shown {
  readonly view: UvView;
  readonly island: Int32Array | null;
  lines: UvLines;
  crowd: Crowding;
  pickedLine: Uint8Array;
  pinnedLine: Uint8Array;
  dimLine: Uint8Array;
  pickedSpot: Uint8Array;
  pinnedSpot: Uint8Array;
  /** Few enough picked spots that their dots always show. */
  few: boolean;
  /** Something is picked, but not everything: the pick stands out. */
  picking: boolean;
}

export class UvCanvas implements UvScreen {
  readonly element: HTMLElement;
  private readonly renderer: CanvasRenderer;
  private readonly scene = new THREE.Scene();
  private readonly camera = new THREE.OrthographicCamera(-1, 1, 1, -1, -10, 10);
  private readonly tileMat = new THREE.MeshBasicMaterial({ color: VIEW_COLOURS.textureTint });
  private readonly dimMat = new THREE.MeshBasicMaterial({ color: VIEW_COLOURS.uvDim, transparent: true, opacity: DIM_OPACITY, depthTest: false });
  private readonly copyDimMat = new THREE.MeshBasicMaterial({ color: VIEW_COLOURS.uvDim, transparent: true, opacity: COPY_DIM_OPACITY, depthTest: false });
  private readonly maskMat = new THREE.MeshBasicMaterial({ color: VIEW_COLOURS.uvDim, transparent: true, opacity: DIM_OPACITY, depthTest: false });
  /**
   * The texture: one quad, over UV 0 to 1 with Repeat off and over everything the camera shows with it on, its texture
   * coordinates its position, so the texture's own wrap tiles it.
   */
  readonly field = quads(1, this.tileMat);
  /** A thin outline round the image itself, shown with Repeat. */
  readonly outline = new THREE.LineLoop(new THREE.BufferGeometry().setFromPoints([new THREE.Vector3(0, 0, 0.015), new THREE.Vector3(1, 0, 0.015), new THREE.Vector3(1, 1, 0.015), new THREE.Vector3(0, 1, 0.015)]), new THREE.LineBasicMaterial({ color: VIEW_COLOURS.uvImageOutline, depthTest: false }));
  /** The dim over every copy of the image (up to four boxes round it), shown with Repeat. */
  readonly copyDim = quads(4, this.copyDimMat);
  /** A sheet piece's dim over the whole view, its sheet's mask repeating (Repeat on); the boxes of `dims` do it for the one image with Repeat off. */
  readonly mask = quads(1, this.maskMat);
  private maskKey = '';
  /** The canvas's own texture for each texture it was given. */
  private readonly copies = new Map<THREE.Texture, THREE.Texture>();
  /** What stops watching each original for its dispose. */
  private readonly copyOffs = new Map<THREE.Texture, () => void>();
  /** The dimmed parts of a sheet round its piece (up to four boxes), Repeat off. */
  readonly dims = new THREE.Group();
  /** Every line of the faces shown, each once. */
  readonly baseLines = lineSet(true);
  /** The picked lines, when the pick is smaller than everything shown or the lines are off. */
  readonly pickLines = lineSet(true);
  /** The lines of the island under the pointer and of the copies stacked on it. */
  readonly hoverLines = lineSet();
  /** The faint lines of `setTrace`, under all the others. */
  readonly traceLines = lineSet(true);
  readonly points = new THREE.Points(new THREE.BufferGeometry(), new THREE.PointsMaterial({ size: 6, sizeAttenuation: false, vertexColors: true, transparent: true, depthTest: false }));
  private size: [number, number] = [1, 1];
  /** The UV at the middle of the canvas, and px a UV unit up; across it is that times the image's aspect. */
  private center: [number, number] = [0.5, 0.5];
  private pxPerUvNow = 256;
  private scheduled = false;
  private disposed = false;
  private bg: UvBackground = { texture: null, size: [256, 256], rect: null };
  private repeatOn: boolean | 'along' = false;
  /** The box last framed, framed again when the image turns out to have another shape. */
  private framed: readonly [number, number, number, number] | null = null;
  /** Where the picture stands in the pane, and which whole sheet of it; null while a UV box is framed. */
  private stand: { readonly rect: readonly [number, number, number, number]; readonly tile: readonly [number, number] } | null = null;
  private shown: Shown | null = null;
  /** The lines of the faces shown were made for another shape of image than the canvas has now (see setBackground). */
  private stale = false;
  /** How many times the lines of a set of faces were worked out (the tests read it). */
  measured = 0;
  private hovered: number | null = null;
  /** The one face (with its island) the hover is on, instead of every copy in its stack; null for the whole stack. */
  private hoverOnly: number | null = null;
  private linesShown = true;
  /** How many draws so far (the smoke and the tests read it). */
  draws = 0;
  private readonly schedule: (fn: () => void) => void;

  constructor(host: HTMLElement, private readonly o: UvCanvasOptions = {}) {
    this.renderer = o.renderer ? o.renderer() : new THREE.WebGLRenderer({ antialias: true });
    this.renderer.setPixelRatio?.(typeof window !== 'undefined' && window.devicePixelRatio ? window.devicePixelRatio : 1);
    this.element = this.renderer.domElement;
    this.element.classList.add('uv-canvas');
    host.append(this.element);
    this.schedule = o.schedule ?? ((fn) => requestAnimationFrame(() => fn()));
    this.outline.frustumCulled = false;
    this.outline.visible = this.copyDim.visible = this.mask.visible = false;
    this.outline.renderOrder = 2;
    this.copyDim.renderOrder = this.mask.renderOrder = 1;
    this.scene.add(this.field, this.mask, this.copyDim, this.outline, this.dims, this.traceLines, this.baseLines, this.pickLines, this.hoverLines, this.points);
    // Just over the other lines, so the pick shows where the two lie at one place.
    this.pickLines.position.z = 0.01;
    this.dims.renderOrder = 1;
    this.traceLines.visible = false;
    this.traceLines.renderOrder = 2;
    // Farther back than the faces' own lines, which then win where the two cross.
    this.traceLines.position.z = -0.005;
    this.baseLines.renderOrder = 2;
    this.pickLines.renderOrder = 3;
    this.hoverLines.renderOrder = 4;
    this.points.renderOrder = 5;
    this.scene.background = new THREE.Color(VIEW_COLOURS.uvBackground);
  }

  // ---------------------------------------------------------------- the view

  /** The image's width over its height (1 with no image), which the view is drawn at. */
  get aspect(): number {
    const [w, h] = this.bg.size;
    return w > 0 && h > 0 ? w / h : 1;
  }
  get uvPerPx(): readonly [number, number] {
    return [1 / (this.pxPerUvNow * this.aspect), 1 / this.pxPerUvNow];
  }
  /** Where the view is: its center, scale and size. A pixel is another place in the image once this has changed. */
  get viewSig(): string {
    return `${this.center[0]},${this.center[1]},${this.pxPerUvNow},${this.size[0]}x${this.size[1]}`;
  }
  /** Px a UV unit up (an image height). */
  get pxPerUv(): number {
    return this.pxPerUvNow;
  }

  /** Screen px (CSS, from the canvas's top left) to UV. */
  toUv(px: readonly [number, number]): [number, number] {
    return [this.center[0] + (px[0] - this.size[0] / 2) / (this.pxPerUvNow * this.aspect), this.center[1] - (px[1] - this.size[1] / 2) / this.pxPerUvNow];
  }
  /** UV to screen px. */
  toPx(uv: readonly [number, number]): [number, number] {
    return [(uv[0] - this.center[0]) * (this.pxPerUvNow * this.aspect) + this.size[0] / 2, (this.center[1] - uv[1]) * this.pxPerUvNow + this.size[1] / 2];
  }

  /** `px` a UV unit up kept in the zoom's bounds, which hold for the image's longer side. */
  private zoomed(px: number): number {
    const longer = Math.max(1, this.aspect);
    return Math.max(MIN_PX_PER_UV / longer, Math.min(MAX_PX_PER_UV / longer, px));
  }

  /** The canvas's size in CSS px (CSS px of the last size set). */
  get sizePx(): readonly [number, number] {
    return this.size;
  }

  /** The canvas's size in CSS px. */
  resize(w: number, h: number): void {
    const s: [number, number] = [Math.max(1, Math.round(w)), Math.max(1, Math.round(h))];
    if (s[0] === this.size[0] && s[1] === this.size[1]) return;
    this.size = s;
    this.renderer.setSize(s[0], s[1]);
    this.invalidate();
  }

  /** Zooms by `factor` keeping the UV under `px` where it is (the wheel). A picture that stands somewhere is back there once it is as small as that. */
  zoomAt(px: readonly [number, number], factor: number): void {
    if (this.stand && factor < 1 && this.pxPerUvNow * factor <= this.stand.rect[3] * 1.001) {
      this.standing(this.stand);
      this.paintLines();
      return this.invalidate();
    }
    this.moved = true;
    const at = this.toUv(px);
    this.pxPerUvNow = this.zoomed(this.pxPerUvNow * factor);
    const now = this.toUv(px);
    this.center = [this.center[0] + at[0] - now[0], this.center[1] + at[1] - now[1]];
    this.filter();
    this.paintLines();
    this.invalidate();
  }

  /** Moves the view by a pointer drag of (dx, dy) px (the middle button). */
  pan(dx: number, dy: number): void {
    this.moved = true;
    this.center = [this.center[0] - dx / (this.pxPerUvNow * this.aspect), this.center[1] + dy / this.pxPerUvNow];
    this.invalidate();
  }

  /** Whether the user has zoomed or panned since the last frame (a resize then keeps the view). */
  moved = false;

  /** Frames UV box [u0, v0, u1, v1] with a margin (the faces shown, or the tile when there are none). */
  frame(b: readonly [number, number, number, number]): void {
    this.stand = null;
    this.outline.position.set(0, 0, 0);
    this.place(b);
    this.paintLines();
    this.invalidate();
  }

  /**
   * Brings UV box `b` into sight in the part `within` of the pane (left, top, width, height), with the same margin, while the picture
   * has a place of its own: it is zoomed as by the wheel, so it stays that way until `standAt` is to put it back.
   */
  lookAt(b: readonly [number, number, number, number], within: readonly [number, number, number, number]): void {
    const w = Math.max(1e-6, b[2] - b[0]), h = Math.max(1e-6, b[3] - b[1]);
    const px = this.zoomed(0.9 * Math.min(Math.max(1, within[2]) / (w * this.aspect), Math.max(1, within[3]) / h));
    this.moved = true;
    this.pxPerUvNow = px;
    this.center = [(b[0] + b[2]) / 2 - (within[0] + within[2] / 2 - this.size[0] / 2) / (px * this.aspect), (b[1] + b[3]) / 2 + (within[1] + within[3] / 2 - this.size[1] / 2) / px];
    this.filter();
    this.paintLines();
    this.invalidate();
  }

  /** Puts the view on UV box `b`, with its margin: the lines are left to be painted. */
  private place(b: readonly [number, number, number, number]): void {
    const w = Math.max(1e-6, b[2] - b[0]), h = Math.max(1e-6, b[3] - b[1]);
    this.moved = false;
    this.framed = b;
    this.center = [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2];
    this.pxPerUvNow = this.zoomed(0.9 * Math.min(this.size[0] / (w * this.aspect), this.size[1] / h));
    this.filter();
  }

  /**
   * Puts the picture at `rect` of the pane: left, top, width, height in CSS px. `tile`: which whole sheet stands there, across and up,
   * [0, 0] when left out. A zoom out stops there, and a new size of the pane is followed by another call. A view that the user has
   * zoomed or moved keeps its zoom, and goes along by whole sheets; `moved` set to false first puts it back.
   */
  standAt(rect: readonly [number, number, number, number], tile: readonly [number, number] = [0, 0]): void {
    const was = this.stand;
    this.stand = { rect, tile };
    this.framed = null;
    this.outline.position.set(tile[0], tile[1], 0);
    if (this.moved && was) this.center = [this.center[0] + (tile[0] - was.tile[0]), this.center[1] + (tile[1] - was.tile[1])];
    else {
      const px = this.pxPerUvNow;
      this.standing(this.stand);
      // How the lines crowd goes by the zoom alone. Lines made for another shape of picture are painted with the faces that come next.
      if (px !== this.pxPerUvNow && !this.stale) this.paintLines();
    }
    this.invalidate();
  }

  /** The view as it is with the picture at its place: the lines are left to be painted. */
  private standing(s: NonNullable<UvCanvas['stand']>): void {
    const [x, y, , h] = s.rect;
    this.moved = false;
    this.pxPerUvNow = Math.max(1, h);
    this.center = [s.tile[0] + (this.size[0] / 2 - x) / (this.pxPerUvNow * this.aspect), s.tile[1] + 1 - (this.size[1] / 2 - y) / this.pxPerUvNow];
    this.filter();
  }

  // ---------------------------------------------------------------- what it draws

  /** Lines of faces drawn faintly over the picture: UV ends, 4 numbers a line; null for none. */
  setTrace(lines: Float32Array | null, strength = TRACE_SHARE): void {
    if (!lines?.length && !this.traceLines.visible) return;
    const n = (lines?.length ?? 0) / 2;
    const at = new Float32Array(n * 3), cols = new Float32Array(n * 4);
    for (let i = 0; i < n; i++) {
      at.set([lines![i * 2]!, lines![i * 2 + 1]!, 0.02], i * 3);
      cols.set([HOVERED[0], HOVERED[1], HOVERED[2], strength], i * 4);
    }
    replace(this.traceLines, at, cols);
    this.invalidate();
  }

  /** The background texture, size and sheet piece; Repeat shows the eight tiles round it, and 'along' those to its sides alone. */
  setBackground(b: UvBackground, repeat: boolean | 'along'): void {
    const was = this.aspect;
    this.bg = b;
    this.repeatOn = repeat;
    this.tileMat.map = this.own(b.texture, b.version);
    this.tileMat.color.set(b.texture ? VIEW_COLOURS.textureTint : VIEW_COLOURS.uvNoTexture);
    this.tileMat.needsUpdate = true;
    this.outline.visible = this.copyDim.visible = repeat !== false;
    for (const d of this.dims.children) (d as THREE.Mesh).geometry.dispose();
    this.dims.clear();
    const piece = b.rect;
    // The sheet round the piece: one mask over the whole view with Repeat on, and else up to four boxes round the one image.
    this.mask.visible = repeat !== false && piece !== null;
    this.dims.visible = !this.mask.visible;
    if (!(piece && repeat) && this.maskKey !== '') {
      // The mask is a texel a sheet texel (8 MB at 2048 px): kept only while a piece shows it.
      (this.maskMat.alphaMap as THREE.Texture | null)?.dispose();
      this.maskMat.alphaMap = null;
      this.maskMat.needsUpdate = true;
      this.maskKey = '';
    }
    if (piece && repeat) {
      const key = `${b.size.join('x')}:${piece.join(',')}`;
      if (key !== this.maskKey) {
        (this.maskMat.alphaMap as THREE.Texture | null)?.dispose();
        this.maskMat.alphaMap = pieceMask(b.size, piece);
        this.maskMat.needsUpdate = true;
        this.maskKey = key;
      }
    } else if (piece) {
      const [u0, v0, u1, v1] = piece;
      const all: [number, number, number, number][] = [[0, 0, 1, v0], [0, v1, 1, 1], [0, v0, u0, v1], [u1, v0, 1, v1]];
      for (const [a, c, e, g] of all.filter(([a, c, e, g]) => e - a > 1e-9 && g - c > 1e-9)) {
        const geo = new THREE.PlaneGeometry(e - a, g - c);
        geo.translate((a + e) / 2, (c + g) / 2, 0.01);
        this.dims.add(new THREE.Mesh(geo, this.dimMat));
      }
    }
    // An image of another shape (another row, or one that has only now arrived): framed again unless the user has moved.
    // The faces shown have their lines made again at its shape, but not now: the faces of a new row are about to be set
    // (setFaces), and measuring and painting the old ones first is work thrown away. Whichever comes first (setFaces,
    // the next draw, or a read of the lines) does it, once.
    if (this.aspect !== was) {
      if (this.shown) this.stale = true;
      if (!this.moved && this.stand) this.standing(this.stand);
      else if (!this.moved && this.framed) this.place(this.framed);
    }
    this.filter();
    this.invalidate();
  }

  /**
   * The canvas's own texture over the same image as `t`: it sets the filter by the zoom, so it never touches a texture
   * the 3D view draws with too (an effect frame is shared). Kept per texture, so a frame that changes (Play) is made once,
   * and freed with the canvas. The copy sets no wrap of its own: it is `t`'s. `version`: of a texture drawn on in place
   * (same object, same image), whose pixels go to the card again when it is another than the copy last sent.
   */
  private own(t: THREE.Texture | null, version?: number): THREE.Texture | null {
    if (!t) return null;
    let c = this.copies.get(t);
    if (c && c.image !== t.image) {
      this.forgetCopy(t);
      c = undefined;
    }
    if (!c) {
      // Full: the one used longest ago goes, not every one (an effect's frames run round in order).
      if (this.copies.size >= MAX_COPIES) this.forgetCopy(this.copies.keys().next().value!);
      c = t.clone();
      // Uploaded as it is, without asking the shared image to be sent again for the view's texture too.
      c.version = Math.max(1, t.version);
      this.copies.set(t, c);
      if (version !== undefined) c.userData.drawn = version;
      // The original goes (its image freed by whoever made it): so does the copy, and the canvas lets go of both.
      const gone = (): void => {
        if (this.copies.get(t) === c) this.forgetCopy(t);
      };
      t.addEventListener('dispose', gone);
      this.copyOffs.set(t, () => t.removeEventListener('dispose', gone));
    } else {
      // Asked for again: it is the newest now.
      this.copies.delete(t);
      this.copies.set(t, c);
      if (version !== undefined && c.userData.drawn !== version) {
        c.userData.drawn = version;
        c.needsUpdate = true;
      }
    }
    return c;
  }

  /** Frees the canvas's copy of `t` and stops watching `t`. */
  private forgetCopy(t: THREE.Texture): void {
    const c = this.copies.get(t);
    // A copy still on the canvas when it goes (its original was freed) is taken off at once, not left to draw as freed.
    if (c && this.tileMat.map === c) {
      this.tileMat.map = null;
      this.tileMat.needsUpdate = true;
      this.invalidate();
    }
    c?.dispose();
    this.copies.delete(t);
    this.copyOffs.get(t)?.();
    this.copyOffs.delete(t);
  }

  get repeat(): boolean | 'along' {
    return this.repeatOn;
  }
  get background(): UvBackground {
    return this.bg;
  }

  /**
   * The faces shown and their picked and pinned corners (`face:corner`). `island` gives each face's island (-1 while it
   * isn't known), `dim` the faces that never stand out (another effect's). The same faces and islands again only change
   * what is picked; the island under the pointer stays.
   */
  setFaces(v: UvView, o: { picked: ReadonlySet<string>; pinned: ReadonlySet<string>; island?: Int32Array; dim?: (f: number) => boolean }): void {
    const had = this.shown;
    const same = had !== null && had.view === v && had.island === (o.island ?? null);
    const s: Shown = same ? had : { view: v, island: o.island ?? null, lines: null!, crowd: null!, pickedLine: null!, pinnedLine: null!, dimLine: null!, pickedSpot: null!, pinnedSpot: null!, few: false, picking: false };
    if (!same) {
      this.stale = false;
      this.measure(s);
      this.shown = s;
      this.hovered = null;
      this.hoverOnly = null;
    } else this.settle();
    const l = s.lines;
    s.pickedLine = new Uint8Array(l.strong.length);
    s.pinnedLine = new Uint8Array(l.strong.length);
    s.dimLine = new Uint8Array(l.strong.length).fill(1);
    s.pickedSpot = new Uint8Array(l.spots.length / 2);
    s.pinnedSpot = new Uint8Array(l.spots.length / 2);
    let corners = 0, picked = 0;
    v.faces.forEach((sf, f) => {
      const dim = o.dim?.(f) === true;
      const on = sf.uvs.map((_, c) => o.picked.has(`${f}:${c}`)), pinned = o.pinned.size ? sf.uvs.map((_, c) => o.pinned.has(`${f}:${c}`)) : null;
      on.forEach((p, c) => {
        const spot = l.cornerSpot[l.cornerStart[f]! + c]!;
        if (p) s.pickedSpot[spot] = 1;
        if (pinned?.[c]) s.pinnedSpot[spot] = 1;
        corners++;
        if (p) picked++;
      });
      sf.outline.forEach(([a, b], k) => {
        const line = l.faceLine[l.faceStart[f]! + k]!;
        if (line < 0) return;
        if (!dim) {
          s.dimLine[line] = 0;
          if (on[a] && on[b]) s.pickedLine[line] = 1;
        }
        if (pinned?.[a] && pinned[b]) s.pinnedLine[line] = 1;
      });
    });
    s.picking = picked > 0 && picked < corners;
    s.few = s.pickedSpot.reduce((n, x) => n + x, 0) <= FEW_DOTS;
    this.paintLines();
    this.invalidate();
  }

  /** Works out the lines of `s` and how they crowd, at the image's proportions. */
  private measure(s: Shown): void {
    this.measured++;
    s.lines = linesOf(s.view, s.island ?? new Int32Array(s.view.faces.length).fill(-1), this.aspect);
    s.crowd = new Crowding(s.lines);
  }

  /** The lines of the faces shown made again at the image's shape now, when it has changed since they were made. */
  private settle(): void {
    if (!this.stale || !this.shown) return;
    this.stale = false;
    this.measure(this.shown);
    this.paintLines();
  }

  /** The lines switch: off hides every line and dot but the pick (everything picked too) and the island under the pointer. */
  get lines(): boolean {
    return this.linesShown;
  }
  set lines(on: boolean) {
    this.linesShown = on;
    this.paintLines();
    this.invalidate();
  }

  /**
   * Makes the island of view face `f`, with every copy stacked on it, stand out; null for none. With `alone` only the
   * island of `f` does, not its copies: copies draw the same lines here, so this shows which of them was taken.
   */
  setHover(f: number | null, alone = false): void {
    this.settle();
    const stack = f === null ? null : (this.shown?.lines.stack[f] ?? null);
    const only = stack !== null && alone ? f : null;
    if (stack === this.hovered && only === this.hoverOnly) return;
    this.hovered = stack;
    this.hoverOnly = only;
    this.paintHover();
    this.invalidate();
  }

  /** The lines of the faces shown (for the tests and the smoke). */
  get linesNow(): UvLines | null {
    this.settle();
    return this.shown?.lines ?? null;
  }

  /** The view's faces standing out under the pointer. */
  get hoveredFaces(): number[] {
    this.settle();
    const out: number[] = [];
    const s = this.shown, only = this.hoverOnly;
    if (this.hovered !== null && s) {
      const isl = s.island, mine = only !== null && isl ? isl[only]! : -1;
      s.lines.stack.forEach((x, f) => void (x === this.hovered && (only === null || f === only || (mine >= 0 && isl![f] === mine)) && out.push(f)));
    }
    return out;
  }

  /** The island under the pointer: its lines alone, so a pointer move costs only them. */
  private paintHover(): void {
    const s = this.shown;
    const at: number[] = [], strong: number[] = [];
    if (s && this.hovered !== null) {
      const l = s.lines;
      const seen = new Map<number, number>();
      for (const f of this.hoveredFaces) for (let e = l.faceStart[f]!; e < l.faceStart[f + 1]!; e++) if (l.faceLine[e]! >= 0) seen.set(l.faceLine[e]!, Math.max(seen.get(l.faceLine[e]!) ?? 0, l.edgeStrong[e]!));
      for (const [line, rim] of seen) {
        at.push(line);
        strong.push(rim);
      }
    }
    const near = s && at.length ? s.crowd.lines(this.pxPerUvNow) : null;
    this.fill(this.hoverLines, at, (i, line) => [HOVERED, strong[i] ? 1 : INNER_SHARE * crowdShare(near![line]! * this.pxPerUvNow)]);
    (this.baseLines.material as THREE.LineBasicMaterial).opacity = this.hovered !== null || s?.picking ? REST_SHARE : 1;
  }

  /** Every line and dot as strong as the zoom leaves it room for. */
  private paintLines(): void {
    this.settle();
    const s = this.shown;
    if (!s) return;
    const l = s.lines, px = this.pxPerUvNow;
    const near = s.crowd.lines(px);
    const share = (line: number): number => {
      const room = crowdShare(near[line]! * px);
      return l.strong[line] ? RIM_LEAST + (1 - RIM_LEAST) * room : INNER_SHARE * room;
    };
    const all = Array.from(l.strong, (_, i) => i);
    const strength = Float32Array.from(l.strong, (_, i) => share(i) * (s.dimLine[i] ? REST_SHARE : 1));
    // The strongest first: where lines cross, a pixel keeps the first.
    this.fill(this.baseLines, this.linesShown ? all.filter((i) => strength[i]! > UNSEEN).sort((a, b) => strength[b]! - strength[a]!) : [], (_i, line) => [s.pinnedLine[line] ? UV_CORNER_PINNED : l.strong[line] ? ISLAND_EDGE : FACE_EDGE, strength[line]!]);
    // A pick smaller than everything is drawn in full but for its inner edges, which give way as any others do. With the
    // lines off, a pick of everything shows too, each line as strong as it would be with them on.
    const pick = (line: number): number => (l.strong[line] && s.picking ? 1 : share(line));
    this.fill(this.pickLines, s.picking || !this.linesShown ? all.filter((i) => s.pickedLine[i] && pick(i) > UNSEEN).sort((a, b) => pick(b) - pick(a)) : [], (_i, line) => [UV_CORNER_PICKED, pick(line)]);
    // ---- dots: picked first, then pinned ones
    const pts: number[] = [], cols: number[] = [];
    const apart = s.few ? null : s.crowd.spots(px, s.pickedSpot);
    const standIns = s.few ? null : this.standIns(s, px);
    s.pickedSpot.forEach((on, i) => {
      const pin = s.pinnedSpot[i] === 1;
      if (!on && !(pin && this.linesShown)) return;
      const a = (pin && this.linesShown) || !apart || standIns!.has(i) ? 1 : crowdShare(apart[i]! * px);
      if (!(a > UNSEEN) || !Number.isFinite(l.spots[i * 2]! + l.spots[i * 2 + 1]!)) return;
      pts.push(l.spots[i * 2]!, l.spots[i * 2 + 1]!, 0.05);
      cols.push(...(on ? UV_CORNER_PICKED : UV_CORNER_PINNED), a);
    });
    // A face whose corners all lie on one spot (a texel's worth or less) has no line to show: a dot stands for it, so an
    // unpicked one is seen too. The picked and pinned corners already have theirs.
    if (this.linesShown) {
      const marked = new Set<number>();
      for (let f = 0; f < l.stack.length; f++) {
        if (l.cornerStart[f]! >= l.cornerStart[f + 1]!) continue;
        let lone = true;
        for (let e = l.faceStart[f]!; e < l.faceStart[f + 1]!; e++) if (l.faceLine[e]! >= 0) lone = false;
        if (!lone) continue;
        const i = l.cornerSpot[l.cornerStart[f]!]!;
        if (marked.has(i) || s.pickedSpot[i] || s.pinnedSpot[i] === 1 || !Number.isFinite(l.spots[i * 2]! + l.spots[i * 2 + 1]!)) continue;
        marked.add(i);
        pts.push(l.spots[i * 2]!, l.spots[i * 2 + 1]!, 0.05);
        cols.push(...ISLAND_EDGE, RIM_LEAST);
      }
    }
    replace(this.points, pts, cols);
    this.paintHover();
  }

  /**
   * The picked spots whose dots show however they crowd, so a pick never fades to nothing: where no edge of an island is
   * among the picked lines (those always show), one spot a cell of STAND_IN_PX px.
   */
  private standIns(s: Shown, px: number): Set<number> {
    const l = s.lines, out = new Set<number>();
    const n = l.stack.length;
    const rimmed = new Set<number>();
    for (let f = 0; f < n; f++) for (let e = l.faceStart[f]!; e < l.faceStart[f + 1]!; e++) if (l.faceLine[e]! >= 0 && l.edgeStrong[e] && s.pickedLine[l.faceLine[e]!]) rimmed.add(l.stack[f]!);
    const taken = new Set<string>();
    for (let f = 0; f < n; f++) {
      if (rimmed.has(l.stack[f]!)) continue;
      for (let c = l.cornerStart[f]!; c < l.cornerStart[f + 1]!; c++) {
        const i = l.cornerSpot[c]!;
        if (!s.pickedSpot[i]) continue;
        const cell = `${Math.floor((l.spots[i * 2]! * this.aspect * px) / STAND_IN_PX)},${Math.floor((l.spots[i * 2 + 1]! * px) / STAND_IN_PX)}`;
        if (taken.has(cell)) continue;
        taken.add(cell);
        out.add(i);
      }
    }
    return out;
  }

  /** Puts `lines` into `set`, each in its color and strength. */
  private fill(set: THREE.LineSegments, lines: readonly number[], look: (i: number, line: number) => readonly [readonly [number, number, number], number]): void {
    const ends = this.shown?.lines.ends;
    const at = new Float32Array(lines.length * 6), cols = new Float32Array(lines.length * 8);
    let n = 0;
    lines.forEach((line, i) => {
      const [c, a] = look(i, line);
      if (!(a > UNSEEN)) return;
      for (let k = 0; k < 2; k++) {
        at.set([ends![line * 4 + k * 2]!, ends![line * 4 + k * 2 + 1]!, 0.02], n * 6 + k * 3);
        cols.set([c[0], c[1], c[2], a], n * 8 + k * 4);
      }
      n++;
    });
    replace(set, at.subarray(0, n * 6), cols.subarray(0, n * 8));
  }

  /** The color dot number `i` (in the view's order, picked and pinned corners only) is drawn in. */
  cornerColor(i: number): [number, number, number] {
    const a = this.points.geometry.getAttribute('color') as THREE.BufferAttribute | undefined;
    return a ? [a.getX(i), a.getY(i), a.getZ(i)] : [0, 0, 0];
  }

  /** Nearest texels once a texel is bigger than a screen pixel, smooth below that. */
  private filter(): void {
    const t = this.tileMat.map;
    if (!t) return;
    const near = this.pxPerUvNow / Math.max(1, this.bg.size[1]) > 1;
    const want = near ? THREE.NearestFilter : THREE.LinearFilter;
    if (t.magFilter !== want) {
      t.magFilter = want;
      t.needsUpdate = true;
    }
  }

  // ---------------------------------------------------------------- drawing

  /** Asks for one draw before the next paint; asking again before it draws changes nothing. */
  invalidate(): void {
    if (this.scheduled || this.disposed) return;
    this.scheduled = true;
    this.schedule(() => this.draw());
  }

  /** The quads follow the view's bounds (l, b, r, t in UV): with Repeat the texture fills them, along only the row of sheets the image stands in; without, it is the image alone. */
  private placeField(l: number, b: number, r: number, t: number): void {
    // The image itself: UV 0 to 1, or the whole sheet that stands in its place.
    const [u, v] = this.stand?.tile ?? [0, 0];
    if (!this.repeatOn) return setQuads(this.field, [[u, v, u + 1, v + 1]], 0);
    if (this.repeatOn === 'along') [b, t] = [Math.max(b, v), Math.min(t, v + 1)];
    setQuads(this.field, [[l, b, r, t]], 0);
    if (this.mask.visible) setQuads(this.mask, [[l, b, r, t]], 0.005);
    // The view less the image: a strip each side, the top and bottom ones only as wide as the image.
    setQuads(this.copyDim, [[l, b, Math.min(r, u), t], [Math.max(l, u + 1), b, r, t], [Math.max(l, u), b, Math.min(r, u + 1), Math.min(t, v)], [Math.max(l, u), Math.max(b, v + 1), Math.min(r, u + 1), t]], 0.005);
  }

  private draw(): void {
    this.scheduled = false;
    if (this.disposed) return;
    this.settle();
    const [w, h] = this.size;
    const hw = w / 2 / (this.pxPerUvNow * this.aspect), hh = h / 2 / this.pxPerUvNow;
    this.camera.left = this.center[0] - hw;
    this.camera.right = this.center[0] + hw;
    this.camera.top = this.center[1] + hh;
    this.camera.bottom = this.center[1] - hh;
    this.camera.updateProjectionMatrix();
    this.placeField(this.camera.left, this.camera.bottom, this.camera.right, this.camera.top);
    this.renderer.render(this.scene, this.camera);
    this.draws++;
    this.element.dataset.draws = String(this.draws);
    this.o.drawn?.();
  }

  /** Drops the renderer and every GPU object it made; the element leaves the page. */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    for (const m of [this.field, this.mask, this.copyDim]) m.geometry.dispose();
    this.outline.geometry.dispose();
    (this.outline.material as THREE.Material).dispose();
    (this.maskMat.alphaMap as THREE.Texture | null)?.dispose();
    for (const t of [...this.copies.keys()]) this.forgetCopy(t);
    this.copyDimMat.dispose();
    this.maskMat.dispose();
    for (const d of this.dims.children) (d as THREE.Mesh).geometry.dispose();
    for (const o of [this.traceLines, this.baseLines, this.pickLines, this.hoverLines, this.points]) {
      o.geometry.dispose();
      (o.material as THREE.Material).dispose();
    }
    this.tileMat.dispose();
    this.dimMat.dispose();
    this.renderer.dispose();
    (this.renderer as { forceContextLoss?: () => void }).forceContextLoss?.();
    this.element.remove();
  }
}
