// SPDX-License-Identifier: MIT
// How long the graphics card takes over a part of the picture, by its own clock (EXT_disjoint_timer_query_webgl2). The page's clock doesn't tell: it hands the work over and goes on, and pictures that come late may be late for something else.
import type * as THREE from 'three';

const TIME_ELAPSED = 0x88bf;
const GPU_DISJOINT = 0x8fbb;
/** Answers come some pictures later. With so many out, none more is asked. */
const MOST_OUT = 4;

/** Measures while `on`; a card without a clock never has an answer. */
export class CardTime {
  on = false;
  private gl: WebGL2RenderingContext | null = null;
  private readonly out: WebGLQuery[] = [];
  private open = false;
  private last: number | null = null;

  /** Of the newest picture with an answer, ms, once: null until there is another. */
  take(): number | null {
    const ms = this.last;
    this.last = null;
    return ms;
  }

  begin(renderer: THREE.WebGLRenderer): void {
    if (!this.on) return;
    if (!renderer.extensions.has('EXT_disjoint_timer_query_webgl2')) return;
    const gl = (this.gl = renderer.getContext() as WebGL2RenderingContext);
    this.read(gl);
    if (this.out.length >= MOST_OUT) return;
    const q = gl.createQuery();
    if (!q) return;
    gl.beginQuery(TIME_ELAPSED, q);
    this.out.push(q);
    this.open = true;
  }

  /** Also after a drawing that failed. */
  end(): void {
    if (!this.open) return;
    this.open = false;
    this.gl!.endQuery(TIME_ELAPSED);
  }

  private read(gl: WebGL2RenderingContext): void {
    while (this.out.length && gl.getQueryParameter(this.out[0]!, gl.QUERY_RESULT_AVAILABLE)) {
      const q = this.out.shift()!;
      const ms = (gl.getQueryParameter(q, gl.QUERY_RESULT) as number) / 1e6;
      gl.deleteQuery(q);
      if (!gl.getParameter(GPU_DISJOINT)) this.last = ms; // else the card's clock was changed meanwhile
    }
  }

  dispose(): void {
    for (const q of this.out.splice(0)) this.gl?.deleteQuery(q);
    this.on = false;
  }
}
