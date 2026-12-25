// SPDX-License-Identifier: MIT
// The game designer's lights for the view: its three suns, fixed in the design's frame, and an ambient that turns with
// the eye (core's editLights; OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesignbase.cpp:72-95,
// OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesigner.cpp:4550-4557). The face material lights each corner with them as the game's
// ship shader does (DESIGNER_LIGHT_GLSL); the rig gives three's own materials (the tool previews) the same suns. No DOM.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';

/** The vertex attribute holding each corner's shine and reflectivity (the face's, 0 when it stores none). */
export const SHINE_ATTRIBUTE = 'shineReflect';

let asked: ReturnType<typeof api.editLights> | null = null;
/** Core's lights, asked for at first use: this file is read before the page's core is there. */
const lights = (): ReturnType<typeof api.editLights> => (asked ??= api.editLights());

/** The uniforms DESIGNER_LIGHT_GLSL reads: the suns in eye space (feet), their colors, attenuation and radius, and the ambient. */
export interface DesignerLightUniforms {
  dlSunPos: { value: THREE.Vector3[] };
  dlSunColour: { value: THREE.Vector3[] };
  dlSunAtten: { value: number[] };
  dlSunRadius: { value: number[] };
  dlAmbient: { value: THREE.Vector3 };
}

/**
 * The one set of uniforms every face material shares (PaintedMaterial, its clones too): the colors, attenuation and
 * radius are core's, and the suns' eye-space places are set before each draw (placeDesignerLight).
 */
export const designerLight = (): DesignerLightUniforms =>
  (uniforms ??= {
    dlSunPos: { value: lights().suns.map((s) => new THREE.Vector3(...s.pos)) },
    dlSunColour: { value: lights().suns.map((s) => new THREE.Vector3(...s.colour)) },
    dlSunAtten: { value: lights().suns.map((s) => s.attenuation) },
    dlSunRadius: { value: lights().suns.map((s) => s.radius) },
    dlAmbient: { value: new THREE.Vector3(...lights().ambient) },
  });
let uniforms: DesignerLightUniforms | null = null;

/**
 * Puts the suns where an eye sees them: each sun's design-space place taken through `designToWorld` (the ship's root)
 * and `worldToEye` (the camera's view matrix), as the game projects them by its model matrix
 * (OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesignbase.cpp:81-93). So they turn with the ship, never with
 * the camera.
 */
export function placeDesignerLight(u: DesignerLightUniforms, designToWorld: THREE.Matrix4, worldToEye: THREE.Matrix4): void {
  const m = new THREE.Matrix4().multiplyMatrices(worldToEye, designToWorld);
  lights().suns.forEach((s, i) => u.dlSunPos.value[i]!.set(...s.pos).applyMatrix4(m));
}

/** The three suns as a shader has them, and what they add to `sum` at P with normal N, seen along V: the ship's look uses the same (ship-light.ts). */
export const SUNS_GLSL: readonly string[] = [
  'uniform vec3 dlSunPos[ 3 ];',
  'uniform vec3 dlSunColour[ 3 ];',
  'uniform float dlSunAtten[ 3 ];',
  'uniform float dlSunRadius[ 3 ];',
];
export const SUN_SUM_GLSL: readonly string[] = [
  '\tfor ( int i = 0; i < 3; i ++ ) {',
  '\t\tvec3 toSun = dlSunPos[ i ] - P;',
  '\t\tfloat d = length( toSun );',
  '\t\tvec3 L = toSun / d;',
  '\t\tfloat NdotL = dot( N, L );',
  '\t\tfloat atten = 1.0 / ( dlSunAtten[ i ] * d * d );',
  '\t\tfloat diskInv = inversesqrt( d * d + dlSunRadius[ i ] * dlSunRadius[ i ] );',
  '\t\tfloat sunCos = clamp( NdotL, -1.0, 1.0 );',
  '\t\tNdotL = max( NdotL, sunCos * d * diskInv + sqrt( 1.0 - sunCos * sunCos ) * dlSunRadius[ i ] * diskInv );',
  '\t\tvec3 H = normalize( L + V );',
  '\t\tfloat spec = ( NdotL > 0.0 && shine >= 1.0 ) ? pow( max( 0.0, dot( N, H ) ), shine ) : 0.0;',
  '\t\tsum += dlSunColour[ i ] * ( max( 0.0, NdotL ) + spec * reflectivity ) * atten;',
  '\t}',
];

/**
 * computeLighting of the game's ship shader for one corner, in eye space (OpenShoresMain@1c4a45c
 * src/lib/graphics/resources/shaders/H_SunLight.glsl:218-249, 301-381; called per corner by
 * OpenShoresMain@1c4a45c src/lib/graphics/resources/shaders/Sc.v.glsl:52-64, the designer's default, per-vertex lighting): the hemispheric
 * ambient with its up the eye's +z, toward the viewer (the designer passes (0, 0, 1) unprojected,
 * OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesigner.cpp:4550-4557); each sun's diffuse over its disk with
 * its attenuation, and Blinn-Phong specular (reflectivity × (N·H)^shine on a lit side, for shine of at least 1); clamped
 * to 0 to 1. The view's orthographic eye looks along -z from everywhere, so V is +z there.
 */
export const DESIGNER_LIGHT_GLSL = [
  ...SUNS_GLSL,
  'uniform vec3 dlAmbient;',
  'vec3 designerLight( vec3 P, vec3 N, float shine, float reflectivity ) {',
  '\tvec3 V = isOrthographic ? vec3( 0.0, 0.0, 1.0 ) : normalize( -P );',
  '\tvec3 sum = dlAmbient * ( dot( N, vec3( 0.0, 0.0, 1.0 ) ) + 1.0 ) / 2.0;',
  ...SUN_SUM_GLSL,
  '\treturn clamp( sum, 0.0, 1.0 );',
  '}',
].join('\n');

/**
 * The designer's lights as three lights, for three's own lit materials (the tool previews, plain Lambert): each sun a
 * DirectionalLight from its place, the ambient a HemisphereLight whose sky is toward the eye. Colors are set as linear
 * values and intensities times π, since three's Lambert divides by π, so a 220 gray sun lights a face turned to it at
 * 220/255 as the game's does. Lambert lights per pixel and both sides, so these previews come close to the faces, not
 * exactly.
 */
export class DesignerRig {
  readonly group = new THREE.Group();
  private readonly suns: THREE.DirectionalLight[];
  private readonly sky: THREE.HemisphereLight;

  constructor() {
    this.suns = lights().suns.map((s) => {
      const l = new THREE.DirectionalLight(undefined, Math.PI);
      l.color.setRGB(s.colour[0], s.colour[1], s.colour[2], THREE.LinearSRGBColorSpace);
      this.group.add(l, l.target);
      return l;
    });
    this.sky = new THREE.HemisphereLight(undefined, undefined, Math.PI);
    this.sky.groundColor.setRGB(0, 0, 0);
    this.sky.color.setRGB(lights().ambient[0], lights().ambient[1], lights().ambient[2], THREE.LinearSRGBColorSpace);
    this.group.add(this.sky);
  }

  /** Puts the suns in the ship's frame (`designToWorld`) and the sky toward the eye (`back`, world, unit). */
  place(designToWorld: THREE.Matrix4, back: readonly [number, number, number]): void {
    const origin = new THREE.Vector3().applyMatrix4(designToWorld);
    lights().suns.forEach((s, i) => {
      const l = this.suns[i]!;
      l.position.set(...s.pos).applyMatrix4(designToWorld);
      l.target.position.copy(origin);
      l.updateMatrixWorld();
      l.target.updateMatrixWorld();
    });
    this.sky.position.set(back[0], back[1], back[2]);
    this.sky.updateMatrixWorld();
  }
}
