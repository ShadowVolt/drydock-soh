// SPDX-License-Identifier: MIT
// The shaders of Preview's planets, clouds and air, built before they are drawn (view/build-programs.ts). Built at their first drawing, one after the other, they stopped the page for nine seconds the first time.
//
// **They are kept for as long as the page lives.** three lets go of a program with the last material that has it, and each run makes its materials anew: these here stay, are never drawn, and so the next start finds every program there.
//
// A program goes by its material's source and settings, by whether it draws to the canvas or into a target, by the lights of the scene, and by whether its points have normals. So these are made by the very functions that make those that are
// drawn, and a new material of the far things belongs in one of the lists below. One left out is built at its first drawing, as before: slower, and nothing worse.
import * as THREE from 'three';
import { buildPrograms, type Pace, type ToBuild } from '../view/build-programs';
import { hazeMaterial, scatterMaterial } from './air-look';
import { cloudPasses, cloudShells, drawTwoPictures } from './clouds';
import { copyMaterial } from './far-stage';
import { airMaterial, depthMaterial, globeUniforms, seaMaterial } from './flying-look';
import { groundMaterials } from './ground-look';
import { kindOf, type Drawn, type DrawnKind } from './planet-level';

function shape(normals: boolean): THREE.BufferGeometry {
  const g = new THREE.BufferGeometry();
  const three = (): THREE.BufferAttribute => new THREE.BufferAttribute(new Float32Array(9), 3);
  g.setAttribute('position', three());
  if (normals) g.setAttribute('normal', three());
  return g;
}

/** Each answer is null, or why one of them can't be drawn with. */
export interface PlanetPrograms {
  /** What a picture from aboard needs. */
  readonly far: Promise<string | null>;
  /** The ground and the sea among the ship, for an eye outside: built once this is called, after those, as the ground's is the largest there is. */
  near(): Promise<string | null>;
  readonly pace: Pace;
}
type Kept = Map<DrawnKind, PlanetPrograms>;
const kept = new WeakMap<THREE.WebGLRenderer, Kept>();
/** Never drawn, and never let go. */
const alive: ToBuild[] = [];

const drawn = new WeakSet<PlanetPrograms>();
/**
 * What is left to be built of the new clouds once all is asked for, by a start or a change to them, before their first picture. The old ones have none of it. On Windows a program that writes two pictures at once is built for the first of them alone when it is asked for, and again at its first drawing, for both
 * (seen by timing, ANGLE over Direct3D 11). That can't be had beside the page: it stops for a second or so. Once on a machine: from then on Chromium has it in its store. So it isn't done while somebody works in the editor.
 */
export async function finishPrograms(renderer: THREE.WebGLRenderer, programs: PlanetPrograms, as: Drawn): Promise<void> {
  if (kindOf(as) !== 'new' || drawn.has(programs) || !renderer.extensions.has('EXT_color_buffer_float')) return;
  drawn.add(programs);
  drawTwoPictures(renderer);
  const gl = renderer.getContext() as WebGL2RenderingContext;
  const done = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
  gl.flush();
  if (!done) return;
  while (!gl.isContextLost() && gl.getSyncParameter(done, gl.SYNC_STATUS) === gl.UNSIGNALED) await new Promise((next) => setTimeout(next, 10));
  gl.deleteSync(done);
}

/** Asks for the planets' programs as `as` draws them, once a page for each kind. `world`: the scene that has the lights of what is drawn to the canvas. `ahead`: nobody waits for them yet, so they are built one at a time; the first call without it has the rest built at once. */
export function planetPrograms(renderer: THREE.WebGLRenderer, camera: THREE.Camera, world: THREE.Scene, as: Drawn, ahead = false): PlanetPrograms {
  const kind = kindOf(as);
  const staged = kind !== 'simple';
  const clouds = kind === 'new' ? 'new' : 'old';
  let had = kept.get(renderer);
  if (!had) {
    kept.set(renderer, (had = new Map()));
    // The card started over: its programs are gone.
    renderer.domElement.addEventListener('webglcontextrestored', () => kept.delete(renderer), { once: true });
  }
  const there = had.get(kind);
  if (there) {
    if (!ahead) there.pace.hurry = true;
    return there;
  }

  const [ground, bare, dark] = [shape(true), shape(false), new THREE.Scene()];
  const u = globeUniforms();
  const none = { value: 0 };
  const of = (g: THREE.BufferGeometry, target: boolean, ...materials: THREE.Material[]): ToBuild[] => materials.map((m) => ({ what: new THREE.Mesh(g, m), target, among: target ? dark : world }));
  // The largest first, as they take the longest.
  const far = [
    ...of(ground, staged, ...groundMaterials(u, {}, none)),
    ...(staged ? of(bare, true, ...cloudPasses(clouds), ...(clouds === 'new' ? [scatterMaterial({})] : []), hazeMaterial({}), copyMaterial()) : []),
    ...of(bare, staged, seaMaterial(u, {}, none, false)),
    ...of(ground, staged, ...cloudShells(u, clouds), airMaterial(u, {})),
    ...of(ground, false, depthMaterial()),
    ...(staged ? of(bare, false, copyMaterial()) : []),
  ];
  const near = [...of(bare, false, seaMaterial(u, {}, none, true)), ...of(ground, false, ...groundMaterials(u, {}, none))];
  alive.push(...far, ...near);
  const pace: Pace = { hurry: !ahead };
  const first = buildPrograms(renderer, camera, far, pace);
  let second: Promise<string | null> | null = null;
  const built: PlanetPrograms = { far: first, near: () => (second ??= first.then(() => (kept.get(renderer) === had ? buildPrograms(renderer, camera, near) : null))), pace };
  had.set(kind, built);
  return built;
}
