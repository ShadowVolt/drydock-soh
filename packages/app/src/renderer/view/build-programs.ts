// SPDX-License-Identifier: MIT
// Shader programs built before they are drawn with, without the page stopping for them. At its first drawing three asks the card for a program's state and names, and waits until it is built: seconds, for a large one.
//
// Three steps, each a little at a time: the programs are asked for, so that the card's driver builds them beside each other on threads of its own (KHR_parallel_shader_compile, by three's compileAsync); then they are waited for by a question
// that doesn't stop the page; then their names are read, which is quick by then as nothing large is on its way to the card.
import * as THREE from 'three';

export interface ToBuild {
  readonly what: THREE.Object3D;
  /** It is drawn into a target, whose colors three writes as they are; else to the canvas. A program goes by that. */
  readonly target: boolean;
  /** The scene whose lights it stands in: a program goes by how many there are. */
  readonly among: THREE.Scene;
}

/** So long at a time, in ms, and then the page has its turn. */
const TURN_MS = 6;
const turn = (): Promise<void> => new Promise((done) => setTimeout(done, 4));

/** three's record of a program (WebGLProgram), as far as it is asked here. */
interface Program {
  isReady?(): boolean;
  getUniforms?(): unknown;
}
export const programsOf = (renderer: THREE.WebGLRenderer): readonly Program[] => (renderer.info.programs ?? []) as unknown as readonly Program[];
const read = new WeakSet<object>();

/** Runs `f` as if what it asks for were drawn into a target. */
function intoTarget<T>(renderer: THREE.WebGLRenderer, f: () => T): T {
  const was = renderer.getRenderTarget();
  const [face, mip] = [renderer.getActiveCubeFace(), renderer.getActiveMipmapLevel()];
  const to = new THREE.WebGLRenderTarget(1, 1, { depthBuffer: false });
  try {
    renderer.setRenderTarget(to);
    return f();
  } finally {
    renderer.setRenderTarget(was, face, mip);
    to.dispose();
  }
}

/** For work nobody waits for: one program at a time, until `hurry` is set. */
export interface Pace {
  hurry: boolean;
}

/** Builds the programs of `all`; the answer, once they can be drawn with, is null, or why one of them can't be. What was thrown away meanwhile isn't waited for. */
export async function buildPrograms(renderer: THREE.WebGLRenderer, camera: THREE.Camera, all: readonly ToBuild[], pace: Pace = { hurry: true }): Promise<string | null> {
  const asked: Promise<unknown>[] = [];
  let began = performance.now();
  for (const { what, target, among } of all) {
    if (performance.now() - began > TURN_MS) {
      await turn();
      began = performance.now();
    }
    const ask = (): Promise<unknown> => renderer.compileAsync(what, camera, among);
    const one = target ? intoTarget(renderer, ask) : ask();
    asked.push(one);
    if (pace.hurry) continue;
    let there = false;
    void one.then(() => (there = true), () => (there = true));
    while (!there && !pace.hurry) await turn();
  }
  await Promise.all(asked);
  return readNames(renderer);
}

/** Reads the names of every program that is built and whose names weren't read yet. */
async function readNames(renderer: THREE.WebGLRenderer): Promise<string | null> {
  let broken: string | null = null;
  let began = performance.now();
  for (const p of [...programsOf(renderer)]) {
    if (read.has(p) || p.isReady?.() === false) continue;
    if (performance.now() - began > TURN_MS) {
      await turn();
      began = performance.now();
    }
    if (!programsOf(renderer).includes(p)) continue; // let go meanwhile
    read.add(p);
    const { debug } = renderer;
    const was = debug.onShaderError;
    debug.onShaderError = (g, program, vertex, fragment) => {
      broken ??= [g.getProgramInfoLog(program), g.getShaderInfoLog(vertex), g.getShaderInfoLog(fragment)].filter(Boolean).join('\n') || 'no reason given';
    };
    try {
      p.getUniforms?.();
    } finally {
      debug.onShaderError = was;
    }
  }
  return broken;
}

/** Every thing in `o` that is drawn, one by one, so that they can be asked for a few at a time. */
export function drawnIn(o: THREE.Object3D): THREE.Object3D[] {
  const all: THREE.Object3D[] = [];
  o.traverse((x) => {
    if ((x as THREE.Mesh).material) all.push(x);
  });
  return all;
}
