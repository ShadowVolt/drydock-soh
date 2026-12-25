// SPDX-License-Identifier: MIT
// The view's face material combines light, self-illumination and glow as the game does
// (OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.v.glsl:63-70,
// OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.f.glsl:79-89, 119-126): the mixed
// color kept in stored values, lit by the designer's light worked out at each corner (designer-light.ts), no emissive. Read as shader text after the
// material's onBeforeCompile has run on three's own Lambert source (no WebGL in Node; the smoke's lit GPU pass draws it).
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import { GAME_LIGHT_GLSL, GLOW_ATTRIBUTE } from '../src/renderer/view/game-light';
import { PaintedMaterial } from '../src/renderer/view/painted-material';
import { designerLight, DESIGNER_LIGHT_GLSL, SHINE_ATTRIBUTE, type DesignerLightUniforms } from '../src/renderer/view/designer-light';

type Compiled = { vertexShader: string; fragmentShader: string; uniforms: Record<string, THREE.IUniform> };

/** The shader PaintedMaterial `m` gives three for Lambert, after its onBeforeCompile; defines as three passes them. */
function compiled(m: THREE.Material): Compiled {
  const shader = {
    uniforms: THREE.UniformsUtils.clone(THREE.ShaderLib.lambert.uniforms),
    vertexShader: THREE.ShaderLib.lambert.vertexShader,
    fragmentShader: THREE.ShaderLib.lambert.fragmentShader,
    defines: { ...(m.defines ?? {}) },
  };
  m.onBeforeCompile(shader as unknown as THREE.WebGLProgramParametersWithUniforms, undefined as unknown as THREE.WebGLRenderer);
  return shader;
}
const count = (s: string, part: string): number => s.split(part).length - 1;

describe('the game light', () => {
  it("the material keeps the mix in stored values and lights it with the designer's light at each corner", () => {
    const m = new PaintedMaterial({ map: new THREE.Texture() });
    const { vertexShader: vs, fragmentShader: fs, uniforms } = compiled(m);
    expect(GLOW_ATTRIBUTE).toBe('glow');
    expect(count(fs, GAME_LIGHT_GLSL)).toBe(1);
    expect(fs).not.toContain('totalEmissiveRadiance *=');
    expect(fs.indexOf('gameStored = sRGBTransferOETF( diffuseColor ).rgb')).toBeLessThan(fs.indexOf('#include <lights_fragment_begin>'));
    // L is the designer's light, worked out per corner in the vertex shader and interpolated; three's lights play no part.
    expect(fs).toContain('vec3 gameLit = gameLight( gameStored, vDesignerLight, selfIllum, vGlow );');
    expect(fs).toContain('vec3 outgoingLight = sRGBTransferEOTF( vec4( gameLit, 1.0 ) ).rgb;');
    // A face with no surface effect has no effect mix (Surface A Task 6: an effect material's own program has it).
    expect(fs).not.toContain('effectMap');
    expect(fs).not.toContain('reflectedLight.directDiffuse + reflectedLight.indirectDiffuse, selfIllum');
    expect(fs).not.toContain('+ totalEmissiveRadiance;');
    expect(count(vs, DESIGNER_LIGHT_GLSL)).toBe(1);
    expect(vs).toContain(`attribute vec2 ${SHINE_ATTRIBUTE};`);
    // After project_vertex, from the stored normal taken by the model-view matrix itself, unflipped (OpenShoresMain@1c4a45c src/lib/graphics/resources/shaders/Sc.v.glsl:52-53).
    const at = vs.indexOf('vDesignerLight = designerLight( mvPosition.xyz, normalize( ( modelViewMatrix * vec4( objectNormal, 0.0 ) ).xyz ), shineReflect.x, shineReflect.y );');
    expect(at).toBeGreaterThan(vs.indexOf('#include <project_vertex>'));
    // The shared uniforms, the same objects the view places before each draw.
    for (const k of Object.keys(designerLight()) as (keyof DesignerLightUniforms)[]) expect(uniforms[k]).toBe(designerLight()[k]);
    expect(compiled(m.clone()).uniforms.dlSunPos).toBe(designerLight().dlSunPos);
    // Each corner's glow color reaches the fragment.
    expect(vs).toContain(`attribute vec3 ${GLOW_ATTRIBUTE};`);
    expect(vs).toContain(`vGlow = ${GLOW_ATTRIBUTE};`);
    // Tone mapping stays off for these materials: it would move the stored result.
    expect(m.toneMapped).toBe(false);
  });

  it("self-illumination is the material's own uniform, and clones keep it", () => {
    const m = new PaintedMaterial();
    m.selfIllumination = 0.5;
    const c = compiled(m);
    expect(c.uniforms.selfIllum!.value).toBe(0.5);
    // A uniform, not a constant: changing it reaches the compiled program.
    m.selfIllumination = 1;
    expect(c.uniforms.selfIllum!.value).toBe(1);
    expect(m.emissive.getHex()).toBe(0);
    // X-Ray's copies and the probe's copy keep the value, each with its own uniform.
    const copy = m.clone();
    expect(copy).toBeInstanceOf(PaintedMaterial);
    expect(copy.selfIllumination).toBe(1);
    copy.selfIllumination = 0;
    expect(m.selfIllumination).toBe(1);
  });

  it("the probe's light is a uniform, 1 by default", () => {
    const m = new PaintedMaterial({ map: new THREE.Texture() });
    m.defines = { DRYDOCK_PROBE: '' };
    expect(m.probeLight).toBe(1);
    const { fragmentShader: fs, uniforms } = compiled(m);
    expect(uniforms.probeLight!.value).toBe(1);
    m.probeLight = 0.25;
    expect(uniforms.probeLight!.value).toBe(0.25);
    expect(count(fs, GAME_LIGHT_GLSL)).toBe(1);
    expect(fs).toContain('gl_FragColor = vec4( gameLight( gameStored, vec3( probeLight ), selfIllum, vGlow ), 1.0 );');
    expect(fs.indexOf('return;')).toBeLessThan(fs.indexOf('#include <lights_fragment_begin>'));
    expect(m.clone().probeLight).toBe(0.25);
  });
});
