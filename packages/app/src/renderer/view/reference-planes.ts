// SPDX-License-Identifier: MIT
// The reference pictures in the 3D view, as Blender draws its reference images: each shown plane a textured quad at
// its opacity, seen from both sides (from behind it reads mirrored), with a 1 px frame, amber when selected. One
// texture per file, kept while any plane uses it, so a big photo is decoded once and not on every redraw. A file that
// can't be read leaves the frame alone at the plane's stored size, with "Picture missing" across it, and is said once
// per file until the next open. Nothing here changes the companion: the panel and the view pane do that through core.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { VIEW_COLOURS } from '../theme';

/** A file's texture: loading, drawn, or missing (its reason said once). */
type Picture = { state: 'loading' | 'ok' | 'missing'; texture: THREE.Texture | null };

/** One drawn plane: its group (placed by its matrix), the picture's material and the frame's. */
interface Drawn {
  plane: api.ReferencePlane;
  group: THREE.Group;
  mesh: THREE.Mesh;
  frame: THREE.LineLoop;
  base: THREE.Matrix4;
  materials: THREE.Material[];
}

const css = (c: number): string => `#${c.toString(16).padStart(6, '0')}`;

/** The plane's own frame: right u by its width, up v by its height, u × v, at its centre. */
function planeMatrix(p: api.ReferencePlane): THREE.Matrix4 {
  const { u, v, origin: o } = p;
  const n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
  const w = p.widthFt;
  const h = p.heightFt;
  return new THREE.Matrix4().set(u[0] * w, v[0] * h, n[0]!, o[0], u[1] * w, v[1] * h, n[1]!, o[1], u[2] * w, v[2] * h, n[2]!, o[2], 0, 0, 0, 1);
}

export class ReferencePlanes {
  readonly group = new THREE.Group();
  private readonly pictures = new Map<string, Picture>();
  private readonly drawn = new Map<string, Drawn>();
  private readonly quad = new THREE.PlaneGeometry(1, 1);
  private readonly outline = new THREE.BufferGeometry().setFromPoints([
    new THREE.Vector3(-0.5, -0.5, 0), new THREE.Vector3(0.5, -0.5, 0), new THREE.Vector3(0.5, 0.5, 0), new THREE.Vector3(-0.5, 0.5, 0),
  ]);
  private readonly frameMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.referenceFrame, transparent: true });
  private readonly frameSelMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.referenceFrameSelected, transparent: true, depthTest: false });
  private missingTexture: THREE.CanvasTexture | null = null;
  private planes: readonly api.ReferencePlane[] = [];
  private selected: string | null = null;
  /** Bumped by forget(): a read that answers after it belongs to an earlier open. */
  private epoch = 0;

  constructor(
    private readonly o: {
      /** The picture's bytes, or why it can't be had. */
      read(file: string): Promise<Uint8Array | { reason: string }>;
      /** A picture can't be read: said once per file per open. */
      missing(file: string, reason: string): void;
      /** Something changed in what is drawn (a picture arrived). */
      changed(): void;
    },
  ) {
    this.group.name = 'reference pictures';
  }

  /** How many planes are drawn. */
  get count(): number {
    return this.drawn.size;
  }

  /** The files whose pictures are missing, for the smoke test. */
  get missingFiles(): string[] {
    return [...this.pictures].filter(([, p]) => p.state === 'missing').map(([f]) => f);
  }

  /** Draws the shown planes of `planes`, `selected`'s frame amber. Textures no plane uses any more are let go. */
  sync(planes: readonly api.ReferencePlane[], selected: string | null): void {
    this.planes = planes;
    this.selected = selected;
    for (const d of this.drawn.values()) this.drop(d);
    this.drawn.clear();
    const used = new Set<string>();
    for (const p of planes) {
      if (!p.shown) continue;
      used.add(p.file);
      this.drawn.set(p.id, this.build(p, p.id === selected));
    }
    for (const [file, pic] of this.pictures) {
      if (used.has(file) || pic.state === 'missing') continue;
      pic.texture?.dispose();
      this.pictures.delete(file);
    }
  }

  /** A new design was opened: every picture is read again, and a missing one is said again. */
  forget(): void {
    this.epoch++;
    for (const p of this.pictures.values()) p.texture?.dispose();
    this.pictures.clear();
  }

  /** Draws plane `id` moved by `m` (a drag's preview; no core call), or where the companion has it with null. */
  setPreview(id: string, m: api.Mat4 | null): void {
    const d = this.drawn.get(id);
    if (!d) return;
    const mm = m === null ? new THREE.Matrix4() : new THREE.Matrix4().set(...(m as unknown as Parameters<THREE.Matrix4['set']>));
    d.group.matrix.multiplyMatrices(mm, d.base);
    d.group.matrixWorldNeedsUpdate = true;
  }

  /** The nearest drawn plane `ray` meets that `pickable` takes, where it meets it and how far along the ray. */
  hit(ray: THREE.Ray, pickable: (p: api.ReferencePlane) => boolean): { id: string; point: api.Vec3; distance: number } | null {
    this.group.updateMatrixWorld(true);
    const caster = new THREE.Raycaster();
    caster.ray.copy(ray);
    let best: { id: string; point: api.Vec3; distance: number } | null = null;
    for (const [id, d] of this.drawn) {
      if (!pickable(d.plane)) continue;
      const h = caster.intersectObject(d.mesh, false)[0];
      if (h && (!best || h.distance < best.distance)) best = { id, point: [h.point.x, h.point.y, h.point.z], distance: h.distance };
    }
    return best;
  }

  /** Where `ray` meets plane `p`'s flat (inside its edges or not), as [right, up] feet from its centre; null when it runs alongside. */
  static onPlane(p: api.ReferencePlane, ray: THREE.Ray): { point: api.Vec3; uv: [number, number] } | null {
    const u = new THREE.Vector3(...p.u);
    const v = new THREE.Vector3(...p.v);
    const n = new THREE.Vector3().crossVectors(u, v);
    const o = new THREE.Vector3(...p.origin);
    const at = ray.intersectPlane(new THREE.Plane().setFromNormalAndCoplanarPoint(n, o), new THREE.Vector3());
    if (!at) return null;
    const rel = at.clone().sub(o);
    return { point: [at.x, at.y, at.z], uv: [rel.dot(u), rel.dot(v)] };
  }

  dispose(): void {
    for (const d of this.drawn.values()) this.drop(d);
    this.drawn.clear();
    this.forget();
    this.quad.dispose();
    this.outline.dispose();
    this.frameMat.dispose();
    this.frameSelMat.dispose();
    this.missingTexture?.dispose();
    this.group.removeFromParent();
  }

  private drop(d: Drawn): void {
    this.group.remove(d.group);
    for (const m of d.materials) m.dispose();
    for (const c of d.group.children) if (c !== d.mesh && c !== d.frame && c instanceof THREE.Mesh) (c.material as THREE.Material).dispose();
  }

  private build(p: api.ReferencePlane, selected: boolean): Drawn {
    const g = new THREE.Group();
    g.name = p.id;
    g.matrixAutoUpdate = false;
    const base = planeMatrix(p);
    g.matrix.copy(base);
    const pic = this.picture(p.file);
    const mat = new THREE.MeshBasicMaterial({
      color: VIEW_COLOURS.textureTint,
      map: pic.state === 'ok' ? pic.texture : null,
      transparent: true,
      opacity: p.opacity,
      side: THREE.DoubleSide,
      forceSinglePass: true,
      depthWrite: false,
    });
    // With no picture yet (loading or missing) the quad is there to pick, but draws nothing.
    mat.visible = pic.state === 'ok';
    const mesh = new THREE.Mesh(this.quad, mat);
    mesh.userData.referenceId = p.id;
    const frame = new THREE.LineLoop(this.outline, selected ? this.frameSelMat : this.frameMat);
    frame.renderOrder = selected ? 3 : 0;
    g.add(mesh, frame);
    const materials: THREE.Material[] = [mat];
    if (pic.state === 'missing') {
      const label = this.missingLabel(p);
      if (label) {
        g.add(label);
        materials.push(label.material as THREE.Material);
      }
    }
    this.group.add(g);
    return { plane: p, group: g, mesh, frame, base, materials };
  }

  /** "Picture missing" across the middle of an empty frame, sized to the plane. */
  private missingLabel(p: api.ReferencePlane): THREE.Mesh | null {
    if (typeof document === 'undefined') return null;
    if (!this.missingTexture) {
      const c = document.createElement('canvas');
      c.width = 512;
      c.height = 64;
      const g = c.getContext('2d');
      if (!g) return null;
      g.font = '600 40px Inter, "Segoe UI", sans-serif';
      g.textAlign = 'center';
      g.textBaseline = 'middle';
      g.fillStyle = css(VIEW_COLOURS.measure);
      g.fillText(TEXT.reference.missingShort, 256, 32);
      this.missingTexture = new THREE.CanvasTexture(c);
    }
    const mat = new THREE.MeshBasicMaterial({ map: this.missingTexture, transparent: true, side: THREE.DoubleSide, forceSinglePass: true, depthWrite: false });
    const label = new THREE.Mesh(this.quad, mat);
    // The words across 0.8 of the width, at the canvas's 8 to 1, and never over half the height.
    let w = 0.8 * p.widthFt;
    let h = w / 8;
    if (h > 0.5 * p.heightFt) [h, w] = [0.5 * p.heightFt, 4 * p.heightFt];
    label.scale.set(w / p.widthFt, h / p.heightFt, 1);
    return label;
  }

  /** The file's picture, starting its read the first time it is asked for. */
  private picture(file: string): Picture {
    let pic = this.pictures.get(file);
    if (pic) return pic;
    pic = { state: 'loading', texture: null };
    this.pictures.set(file, pic);
    const epoch = this.epoch;
    const settle = (): void => {
      // Drawn again with the picture (or the missing label) in place.
      if (epoch === this.epoch) this.sync(this.planes, this.selected);
      this.o.changed();
    };
    void this.o.read(file).then(
      (r) => {
        if (epoch !== this.epoch || this.pictures.get(file) !== pic) return;
        if (!(r instanceof Uint8Array)) {
          pic.state = 'missing';
          this.o.missing(file, r.reason);
          return settle();
        }
        const url = URL.createObjectURL(new Blob([r as Uint8Array<ArrayBuffer>], { type: 'image/png' }));
        new THREE.TextureLoader().load(
          url,
          (t) => {
            URL.revokeObjectURL(url);
            if (epoch !== this.epoch || this.pictures.get(file) !== pic) return void t.dispose();
            t.colorSpace = THREE.SRGBColorSpace;
            pic.texture = t;
            pic.state = 'ok';
            settle();
          },
          undefined,
          () => {
            URL.revokeObjectURL(url);
            if (epoch !== this.epoch || this.pictures.get(file) !== pic) return;
            pic.state = 'missing';
            this.o.missing(file, TEXT.reference.cantRead(file));
            settle();
          },
        );
      },
      () => undefined,
    );
    return pic;
  }
}
