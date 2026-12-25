// SPDX-License-Identifier: MIT
// The GPU half of the parity check, as far as Node can see it (no WebGL here): the probe branch of PaintedMaterial's
// shader, read as text after its onBeforeCompile has run on three's own Lambert source. The draw itself runs in the
// smoke's parity cases, wherever WebGL starts.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { PaintedMaterial, PROBE_UV_ATTRIBUTE } from '../src/renderer/view/painted-material';
import { probeCamera, probeGeometry } from '../src/renderer/view/parity-pass';
import { GLOW_ATTRIBUTE } from '../src/renderer/view/game-light';

/** The shader PaintedMaterial `m` gives three for Lambert, after its onBeforeCompile; defines as three passes them. */
function compiled(m: THREE.Material): { vertexShader: string; fragmentShader: string } {
  const shader = {
    uniforms: THREE.UniformsUtils.clone(THREE.ShaderLib.lambert.uniforms),
    vertexShader: THREE.ShaderLib.lambert.vertexShader,
    fragmentShader: THREE.ShaderLib.lambert.fragmentShader,
    defines: { ...(m.defines ?? {}) },
  };
  m.onBeforeCompile(shader as unknown as THREE.WebGLProgramParametersWithUniforms, undefined as unknown as THREE.WebGLRenderer);
  return { vertexShader: shader.vertexShader, fragmentShader: shader.fragmentShader };
}

const probe = (): PaintedMaterial => {
  const m = new PaintedMaterial({ map: new THREE.Texture() });
  m.defines = { DRYDOCK_PROBE: '' };
  return m;
};

/** The line that mixes the paint over the texel in stored (sRGB) values, as normal drawing has it. */
const PAINT_MIX = 'diffuseColor.rgb = sRGBTransferEOTF( vec4( max( mix( sRGBTransferOETF( diffuseColor ).rgb, vPaint.rgb, vPaint.a ), 0.0 ), 1.0 ) ).rgb;';
const count = (s: string, part: string): number => s.split(part).length - 1;

describe('the probe branch', () => {
  it('the probe branch reads probeUv at level 0 and skips lighting', () => {
    expect(PROBE_UV_ATTRIBUTE).toBe('probeUv');
    const { vertexShader: vs, fragmentShader: fs } = compiled(probe());
    expect(vs).toContain(`attribute vec2 ${PROBE_UV_ATTRIBUTE};`);
    expect(vs).toContain(`vProbeUv = ${PROBE_UV_ATTRIBUTE};`);
    expect(fs).toContain('textureLod( map, vProbeUv, 0.0 )');
    // The map's own read (texture2D at vMapUv, a level the screen picks) is gone.
    expect(fs).not.toContain('#include <map_fragment>');
    expect(count(fs, PAINT_MIX)).toBe(1);
    // The mixed colour in stored values, lit by the probe's own light (1 by default: the colour itself), alpha 1, and
    // back before three's lights are worked out.
    const ret = fs.indexOf('return;');
    expect(ret).toBeGreaterThan(fs.indexOf(PAINT_MIX));
    expect(fs.slice(fs.indexOf(PAINT_MIX), ret)).toContain('gl_FragColor = vec4( gameLight( gameStored, vec3( probeLight ), selfIllum, vGlow ), 1.0 );');
    expect(ret).toBeLessThan(fs.indexOf('#include <lights_fragment_begin>'));
  });

  it('normal drawing mixes the paint once and lights the stored result as the game does', () => {
    // Replaces the hash pin of the shader as it was before the probe branch: normal drawing now combines light,
    // self-illumination and glow as the game does (game-light.test.ts), so the durable guards are these.
    const { vertexShader: vs, fragmentShader: fs } = compiled(new PaintedMaterial({ map: new THREE.Texture() }));
    expect(fs).not.toContain('vProbeUv');
    expect(vs).not.toContain(PROBE_UV_ATTRIBUTE);
    expect(count(fs, PAINT_MIX)).toBe(1);
    expect(fs.indexOf(PAINT_MIX)).toBeLessThan(fs.indexOf('gameStored = sRGBTransferOETF( diffuseColor ).rgb'));
    expect(count(fs, 'gameLight( gameStored, vDesignerLight, selfIllum, vGlow )')).toBe(1);
  });

  it('the probe gets its own program', () => {
    const plain = new PaintedMaterial();
    const p = probe();
    expect(p.customProgramCacheKey()).not.toBe(plain.customProgramCacheKey());
    // A clone (X-Ray's copies, the probe's own copy) keeps the subclass and so the paint.
    const copy = plain.clone();
    expect(copy).toBeInstanceOf(PaintedMaterial);
    expect(copy.customProgramCacheKey()).toBe(plain.customProgramCacheKey());
  });

  it('the probe frames the inner circle of the roomiest triangle, and leaves out only truly degenerate ones', () => {
    const geo = (xs: number[]): THREE.BufferGeometry => new THREE.BufferGeometry().setAttribute('position', new THREE.Float32BufferAttribute(xs, 3));
    // A sliver as Normandy holds them (three corners in a line to float precision, far from the origin), then a proper
    // triangle, both counter-clockwise from +z.
    const sliver = [240, 0, 0, 241, 0, 0, 242, 1e-7, 0];
    const fat = [5, 0, 0, 6, 0, 0, 5, 1, 0];
    const cam = probeCamera(geo([...sliver, ...fat]))!;
    expect(cam).not.toBeNull();
    // On the fat triangle's incenter, looking down -z at its front, the frame no wider than its inner circle.
    const r = 1 / (2 + Math.SQRT2);
    const centre = new THREE.Vector3(5 + r, r, 0);
    const look = new THREE.Vector3();
    cam.getWorldDirection(look);
    expect(look.z).toBeCloseTo(-1, 6);
    const p = centre.clone().project(cam);
    expect(Math.hypot(p.x, p.y)).toBeLessThan(1e-5);
    expect(cam.right - cam.left).toBeLessThanOrEqual(2 * r + 1e-9);
    expect(probeCamera(geo(sliver))).toBeNull();
    // A trim strip 100 ft long and 0.05 ft wide is thin to look at, but not degenerate: it is framed.
    expect(probeCamera(geo([0, 0, 0, 100, 0, 0, 0, 0.05, 0]))).not.toBeNull();
  });

  it("the probe copy carries the probe triangle's mean glow at every corner, as it carries the probe UV", () => {
    const src = new THREE.BufferGeometry();
    src.setAttribute('position', new THREE.Float32BufferAttribute([0, 0, 0, 1, 0, 0, 0, 1, 0, 5, 0, 0, 6, 0, 0, 5, 1, 0], 3));
    src.setAttribute('normal', new THREE.Float32BufferAttribute(new Array(18).fill(0), 3));
    src.setAttribute('paint', new THREE.Float32BufferAttribute(new Array(24).fill(0), 4));
    // Triangle 0's corners glow red 0.3, 0.6, 0.9 (mean 0.6); triangle 1's glow white.
    src.setAttribute(GLOW_ATTRIBUTE, new THREE.Float32BufferAttribute([0.3, 0, 0, 0.6, 0, 0, 0.9, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1], 3));
    const g = probeGeometry(src, [0, 1], [0.25, 0.75]);
    const glow = g.getAttribute(GLOW_ATTRIBUTE);
    expect(glow.count).toBe(6);
    for (let i = 0; i < 6; i++) expect([+glow.getX(i).toFixed(6), glow.getY(i), glow.getZ(i)], `corner ${i}`).toEqual([0.6, 0, 0]);
  });
});
