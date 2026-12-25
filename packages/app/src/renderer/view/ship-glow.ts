// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// The light a ship in the game adds to what is behind it, in the look "As in game": its lamps' and engines' glow, the engines'
// streaks, and the shield bubble; in Preview the beacons' beams too. Core gives the shapes, pictures and colors (core-rs: render/hull_states.rs, scene.rs `sprites_of`);
// here they are added up in stored values, as the game's blending does and a render's too (render/game_draw.rs).
import * as THREE from 'three';
import type { Beacon, EngineStreaks, LightSprite, ShieldBubble } from '@drydock-soh/core/api';
import { FOV_DEG } from './camera-math';

/** From the eye to the picture, in pixels, of the window the game sizes its sprites for: 1440 tall, seeing 60 degrees (rust: game_draw.rs `sprite_window_focal`). */
const WINDOW_FOCAL = 720 / Math.tan(Math.PI / 6);
/** Of the ship's see-through parts these are drawn before, as in the game; the bubble comes after all. */
const GLOW_ORDER = -0.5;
const SHIELD_ORDER = 1;

const VERTEX_CLIP = '#include <clipping_planes_vertex>';
const FRAGMENT_TOP = 'uniform sampler2D map;\n#include <clipping_planes_pars_fragment>';

/** Added to what is there; nothing is hidden by it. */
const added = (o: THREE.ShaderMaterialParameters): THREE.ShaderMaterial =>
  new THREE.ShaderMaterial({
    transparent: true, depthWrite: false, clipping: true, toneMapped: false,
    blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneFactor, blendSrcAlpha: THREE.ZeroFactor, blendDstAlpha: THREE.OneFactor,
    ...o,
  });

/** SpriteSize.v.glsl: size / (0.2 (z + 3)), z a near plane's a foot away: how far off, less 2 (OpenShoresMain@063e763 src/lib/graphics/resources/shaders/SpriteSize.v.glsl:18). */
const spriteMaterial = (map: THREE.Texture): THREE.ShaderMaterial =>
  added({
    uniforms: { map: { value: map }, focal: { value: 1 }, farOff: { value: 0 } },
    vertexShader: `attribute float size;\nattribute vec3 tint;\nuniform float focal;\nuniform float farOff;\nvarying vec3 vTint;\n#include <clipping_planes_pars_vertex>
void main() {
	vTint = tint;
	vec4 mvPosition = modelViewMatrix * vec4( position, 1.0 );
	gl_Position = projectionMatrix * mvPosition;
	float away = isOrthographic ? farOff : - mvPosition.z;
	gl_PointSize = min( 2048.0, min( size, max( 0.0, size / ( 0.2 * ( away + 1.0 ) ) ) ) ) * focal / ${WINDOW_FOCAL.toFixed(4)};
	${VERTEX_CLIP}
}`,
    fragmentShader: `varying vec3 vTint;\n${FRAGMENT_TOP}
void main() {
	#include <clipping_planes_fragment>
	vec4 texel = texture2D( map, vec2( gl_PointCoord.x, 1.0 - gl_PointCoord.y ) );
	gl_FragColor = vec4( texel.rgb * vTint * texel.a, 1.0 );
}`,
  });

const streakMaterial = (): THREE.ShaderMaterial =>
  added({
    side: THREE.DoubleSide,
    uniforms: { map: { value: null }, tint: { value: new THREE.Vector3() } },
    vertexShader: `varying vec2 vAt;\n#include <clipping_planes_pars_vertex>
void main() {
	vAt = uv;
	vec4 mvPosition = modelViewMatrix * vec4( position, 1.0 );
	gl_Position = projectionMatrix * mvPosition;
	${VERTEX_CLIP}
}`,
    fragmentShader: `varying vec2 vAt;\nuniform vec3 tint;\n${FRAGMENT_TOP}
void main() {
	#include <clipping_planes_fragment>
	vec4 texel = texture2D( map, vAt );
	gl_FragColor = vec4( texel.rgb * tint * texel.a, 1.0 );
}`,
  });

/** Shield.f.glsl, its four passes in one (OpenShoresMain@063e763 src/lib/graphics/resources/shaders/Shield.f.glsl:27-133). */
const shieldMaterial = (): THREE.ShaderMaterial =>
  added({
    uniforms: { map: { value: null }, tint: { value: new THREE.Vector3() }, middle: { value: new THREE.Vector3() }, side: { value: 0 }, edge: { value: 0 }, offsets: { value: [0, 1, 2, 3].map(() => new THREE.Vector2()) } },
    vertexShader: `uniform vec3 middle;\nvarying vec2 vAt;\nvarying vec3 vFrom;\n#include <clipping_planes_pars_vertex>
void main() {
	vAt = uv;
	vFrom = position - middle;
	vec4 mvPosition = modelViewMatrix * vec4( position, 1.0 );
	gl_Position = projectionMatrix * mvPosition;
	${VERTEX_CLIP}
}`,
    fragmentShader: `varying vec2 vAt;\nvarying vec3 vFrom;\nuniform vec3 tint;\nuniform float side;\nuniform float edge;\nuniform vec2 offsets[ 4 ];\n${FRAGMENT_TOP}
void main() {
	#include <clipping_planes_fragment>
	vec3 near = max( vec3( 0.0 ), ( abs( normalize( vFrom ) ) - edge ) / ( 1.0 - edge ) );
	vec3 sum = vec3( 0.0 );
	for ( int i = 0; i < 4; i ++ ) sum += texture2D( map, vAt + offsets[ i ] ).rgb;
	gl_FragColor = vec4( sum * tint * side * ( near.x + near.y + near.z ), 1.0 );
}`,
  });

/** What glows now. */
export interface Glowing {
  readonly sprites: readonly LightSprite[];
  readonly streaks: EngineStreaks | null;
  readonly shield: ShieldBubble | null;
  /** The beacons that are lit, and how far round they are, in radians. */
  readonly beacons?: { readonly all: readonly Beacon[]; readonly turn: number };
}

/** The beams' picture, and a beam's length and width (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:16201-16258). */
const BEAM = 'txLightHeadlight.png';
const BEAM_FT = 3 * 3.280839895013123;
/** The two beams on the plane that turns: from the middle along y and against it, the picture's lower edge in the middle. */
function beams(): THREE.BufferGeometry {
  const at: number[] = [];
  const uv: number[] = [];
  for (const y of [BEAM_FT, -BEAM_FT]) {
    for (const [s, t] of [[0, 0], [0, 1], [1, 1], [1, 1], [1, 0], [0, 0]] as const) {
      at.push((s - 0.5) * BEAM_FT, t * y, 0);
      uv.push(s, t);
    }
  }
  return new THREE.BufferGeometry().setAttribute('position', new THREE.Float32BufferAttribute(at, 3)).setAttribute('uv', new THREE.Float32BufferAttribute(uv, 2));
}

export class ShipGlow {
  readonly group = new THREE.Group();
  private readonly sprites = new Map<string, { readonly material: THREE.ShaderMaterial; readonly points: THREE.Points }>();
  private readonly streak = new THREE.Mesh(new THREE.BufferGeometry(), streakMaterial());
  private readonly bubble = new THREE.Mesh(new THREE.BufferGeometry(), shieldMaterial());
  private beacons: { readonly mesh: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>; readonly along: THREE.Quaternion }[] = [];
  private readonly raw: (file: string) => THREE.Texture | null;
  private now: Glowing = { sprites: [], streaks: null, shield: null };
  private planes: readonly THREE.Plane[];

  /** `raw`: a picture of the game's by its file, as stored; null until it is here. */
  constructor(raw: (file: string) => THREE.Texture | null, planes: readonly THREE.Plane[]) {
    this.raw = raw;
    this.planes = planes;
    this.group.name = 'ship glow';
    this.group.userData.onClip = (p: readonly THREE.Plane[]): void => {
      this.planes = p;
      this.clip();
    };
    this.streak.renderOrder = GLOW_ORDER;
    this.bubble.renderOrder = SHIELD_ORDER;
    for (const m of [this.streak, this.bubble]) {
      m.frustumCulled = false;
      m.raycast = () => undefined;
      m.visible = false;
      this.group.add(m);
    }
    this.clip();
  }

  /** Shows `g` from the next draw on; what is the same object as before is left as it is. */
  show(g: Glowing): void {
    const was = this.now;
    this.now = g;
    if (g.sprites !== was.sprites || g.streaks?.glow !== was.streaks?.glow) this.setSprites();
    if (g.beacons?.all !== was.beacons?.all) this.setBeacons(g.beacons?.all ?? []);
    if (g.beacons) for (const b of this.beacons) b.mesh.quaternion.copy(b.along).multiply(new THREE.Quaternion().setFromAxisAngle(ALONG, g.beacons.turn));
    if (g.streaks !== was.streaks && g.streaks) {
      this.shape(this.streak, g.streaks.position, g.streaks.uv);
      (this.streak.material.uniforms.tint!.value as THREE.Vector3).set(...g.streaks.color);
    }
    if (g.shield && g.shield !== was.shield) {
      const s = g.shield;
      // A bubble that only drifted has the same ball: nothing is uploaded again.
      if (s.position !== was.shield?.position) this.shape(this.bubble, outward(s.position, 3), outward(s.uv, 2));
      const u = this.bubble.material.uniforms;
      (u.tint!.value as THREE.Vector3).set(...s.color);
      (u.middle!.value as THREE.Vector3).set(...s.center);
      u.side!.value = s.side;
      u.edge!.value = s.edge;
      s.offsets.forEach(([x, y], i) => (u.offsets!.value as THREE.Vector2[])[i]!.set(x, y));
    }
  }

  /** Before a draw by `cam`, `high` pixels of the device tall: the sprites' size, whether the eye is in the bubble, and the pictures that have come. */
  place(cam: THREE.Camera, high: number): void {
    const { streaks, shield } = this.now;
    const scale = (cam.projectionMatrix.elements[5]! * high) / 2;
    const ortho = cam instanceof THREE.OrthographicCamera;
    // An orthographic view's sprites are those of a camera as far off as makes the ship as large.
    const focal = ortho ? high / 2 / Math.tan((FOV_DEG * Math.PI) / 360) : scale;
    for (const [file, s] of this.sprites) {
      const map = this.raw(file);
      s.points.visible = map !== null;
      s.material.uniforms.map!.value = map;
      s.material.uniforms.focal!.value = focal;
      s.material.uniforms.farOff!.value = scale > 0 ? focal / scale : 0;
    }
    this.picture(this.streak, streaks && streaks.position.length ? streaks.picture : null);
    this.picture(this.bubble, shield?.picture ?? null);
    for (const b of this.beacons) this.picture(b.mesh, BEAM);
    if (shield) {
      // From within, all of it shows: measured from the ship's origin, as the game does (rust: hull_states.rs `holds`).
      const eye = new THREE.Vector3().setFromMatrixPosition(cam.matrixWorld);
      const within = !ortho && (eye.x / shield.radii[0]) ** 2 + (eye.y / shield.radii[1]) ** 2 + (eye.z / shield.radii[2]) ** 2 <= 1.01;
      const side = within ? THREE.DoubleSide : THREE.FrontSide;
      if (this.bubble.material.side !== side) {
        this.bubble.material.side = side;
        this.bubble.material.needsUpdate = true;
      }
    }
  }

  dispose(): void {
    for (const s of this.sprites.values()) {
      s.points.geometry.dispose();
      s.material.dispose();
    }
    this.sprites.clear();
    this.setBeacons([]);
    for (const m of [this.streak, this.bubble]) {
      m.geometry.dispose();
      m.material.dispose();
    }
    this.group.clear();
  }

  private setSprites(): void {
    const { sprites, streaks } = this.now;
    const all: LightSprite[] = [...sprites, ...(streaks?.glow.map((g) => ({ ...g, file: streaks.glowPicture })) ?? [])];
    for (const [file, s] of this.sprites) {
      if (all.some((x) => x.file === file)) continue;
      s.points.removeFromParent();
      s.points.geometry.dispose();
      s.material.dispose();
      this.sprites.delete(file);
    }
    for (const file of new Set(all.map((x) => x.file))) {
      let s = this.sprites.get(file);
      if (!s) {
        const material = spriteMaterial(new THREE.Texture());
        material.clippingPlanes = [...this.planes];
        const points = new THREE.Points(new THREE.BufferGeometry(), material);
        points.renderOrder = GLOW_ORDER;
        points.frustumCulled = false;
        points.raycast = () => undefined;
        s = { material, points };
        this.sprites.set(file, s);
        this.group.add(points);
      }
      const of = all.filter((x) => x.file === file);
      const g = new THREE.BufferGeometry();
      g.setAttribute('position', new THREE.Float32BufferAttribute(of.flatMap((x) => [...x.at]), 3));
      g.setAttribute('size', new THREE.Float32BufferAttribute(of.map((x) => x.size), 1));
      g.setAttribute('tint', new THREE.Float32BufferAttribute(of.flatMap((x) => [...x.color]), 3));
      s.points.geometry.dispose();
      s.points.geometry = g;
    }
  }

  private setBeacons(all: readonly Beacon[]): void {
    for (const { mesh } of this.beacons) {
      mesh.removeFromParent();
      mesh.geometry.dispose();
      mesh.material.dispose();
    }
    this.beacons = all.map((b) => {
      const mesh = new THREE.Mesh(beams(), streakMaterial());
      mesh.position.set(...b.at);
      mesh.renderOrder = GLOW_ORDER;
      mesh.frustumCulled = false;
      mesh.raycast = () => undefined;
      mesh.visible = false;
      mesh.material.clippingPlanes = [...this.planes];
      (mesh.material.uniforms.tint!.value as THREE.Vector3).set(...b.color);
      this.group.add(mesh);
      const axis = new THREE.Vector3(...b.axis);
      return { mesh, along: axis.lengthSq() > 0 ? alongTo(axis) : new THREE.Quaternion() };
    });
  }

  private shape(m: THREE.Mesh, position: Float32Array, uv: Float32Array): void {
    m.geometry.dispose();
    m.geometry = new THREE.BufferGeometry();
    m.geometry.setAttribute('position', new THREE.BufferAttribute(position, 3));
    m.geometry.setAttribute('uv', new THREE.BufferAttribute(uv, 2));
  }

  private picture(m: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>, file: string | null): void {
    const map = file === null ? null : this.raw(file);
    m.visible = map !== null;
    m.material.uniforms.map!.value = map;
  }

  private clip(): void {
    for (const m of [this.streak.material, this.bubble.material, ...this.beacons.map((b) => b.mesh.material), ...[...this.sprites.values()].map((s) => s.material)]) {
      m.clippingPlanes = [...this.planes];
      m.needsUpdate = true;
    }
  }
}

const ALONG = new THREE.Vector3(1, 0, 0);
/** The turn that lays x along `axis`; the other way outright, it goes about x itself and so changes nothing (AuPoint::GetAlignmentTransform, OpenShoresMain@063e763 src/lib/math/aupoint.cpp:224-256). */
const alongTo = (axis: THREE.Vector3): THREE.Quaternion => (axis.x < -1 + 1e-12 ? new THREE.Quaternion().setFromAxisAngle(ALONG, Math.PI) : new THREE.Quaternion().setFromUnitVectors(ALONG, axis));

/** The game's fronts are clockwise and three's are not: corners a, b, c as a, c, b, `each` numbers a corner. */
export function outward(list: Float32Array, each: number): Float32Array {
  const out = new Float32Array(list.length);
  for (let t = 0; t < list.length; t += 3 * each) {
    [0, 2, 1].forEach((from, to) => out.set(list.subarray(t + from * each, t + (from + 1) * each), t + to * each));
  }
  return out;
}
