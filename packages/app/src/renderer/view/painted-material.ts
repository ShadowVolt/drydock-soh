// SPDX-License-Identifier: MIT
// The ship's face material: three's Lambert with each face's paint mixed over its texel and the light combined with
// it as the game's surface shader does. No DOM: it runs in Node for tests.
import * as THREE from 'three';
import { GAME_LIGHT_GLSL, GLOW_ATTRIBUTE } from './game-light';
import { designerLight, DESIGNER_LIGHT_GLSL, SHINE_ATTRIBUTE } from './designer-light';
import { ROOM_UP_ATTRIBUTE, SHIP_FRAGMENT_GLSL, SHIP_LIGHT_GLSL, shipUniforms } from './ship-light';
import { ABOARD_LIGHT_GLSL, ABOARD_VERTEX_GLSL, aboardUniforms, ROOM_GLOW_ATTRIBUTE, ROOM_LIGHT_ATTRIBUTE } from './room-light';

/** The vertex attribute holding each face's paint: r, g, b and the blend amount, each 0 to 1 (core's facePaint). */
export const PAINT_ATTRIBUTE = 'paint';

/** The probe copy's vertex attribute (parity-pass.ts): the UV each probed face is read at, the same at every corner. */
export const PROBE_UV_ATTRIBUTE = 'probeUv';

/** Each corner's effect UV (AuScPoint m_EffTx, m_EffTy, as core's cornerEffect reads it): where the effect frame lands. */
export const EFFECT_UV_ATTRIBUTE = 'effUv';
/** Each corner's effect intensity (AuScPoint m_EffInt, 1 when the corner stores none): the effect texel is scaled by it. */
export const EFFECT_INT_ATTRIBUTE = 'effInt';

/**
 * The surface effect over the lit color, as the game's shader does it for effectApply 2 (the unlit effects, the only
 * kind the designer and a ship draw: OpenShoresMain@1c4a45c src/lib/graphics/resources/shaders/Sc.f.glsl:103-118):
 * after the light and the glow, the effect texel times the corner's intensity (all four channels, vertEffCoord.z) is
 * mixed in by its own alpha, and the alpha rises to it so the effect shows bright on a see-through face. The frame is
 * read as stored (its texture carries no color space), so the mix is in stored values, as the game's is.
 */
const EFFECT_MIX = [
  '\tif ( effectOn > 0.5 ) {',
  '\t\tvec4 unlitEffect = texture2D( effectMap, vEffUv ) * vEffInt;',
  '\t\tgameLit = mix( gameLit, unlitEffect.rgb, unlitEffect.a );',
  '\t\tdiffuseColor.a = max( unlitEffect.a, diffuseColor.a );',
  '\t}',
].join('\n');

/**
 * The line that mixes the paint over the texel in stored values: one line, shared by normal drawing and the probe. Not under 0: the
 * interpolated share of a full paint can come out a hair over 1, and three's transfer function makes NaN of a negative, which draws as
 * full brightness (red paint speckled with cyan). The game mixes stored values and has no such function.
 */
const PAINT_MIX = '\tif ( vPaint.a > 0.0 ) diffuseColor.rgb = sRGBTransferEOTF( vec4( max( mix( sRGBTransferOETF( diffuseColor ).rgb, vPaint.rgb, vPaint.a ), 0.0 ), 1.0 ) ).rgb;';
/** The mixed colour kept in stored values, the game's S. */
const KEEP_STORED = '\tvec3 gameStored = sRGBTransferOETF( diffuseColor ).rgb;';

/**
 * The designer's light at a corner, in the vertex shader after project_vertex: P its eye-space place, N its stored normal
 * taken by the model-view matrix itself and normalized, as Sc.v.glsl does (OpenShoresMain@1c4a45c
 * src/lib/graphics/resources/shaders/Sc.v.glsl:52-53), with the face's shine and reflectivity.
 */
const DESIGNER_LIGHT_AT = `\tvDesignerLight = designerLight( mvPosition.xyz, normalize( ( modelViewMatrix * vec4( objectNormal, 0.0 ) ).xyz ), ${SHINE_ATTRIBUTE}.x, ${SHINE_ATTRIBUTE}.y );`;

/** The same corner for the light aboard, which is worked out at the pixel (room-light.ts). */
const ABOARD_LIGHT_AT = [
  '\tvEyeP = mvPosition.xyz;',
  '\tvEyeN = normalize( ( modelViewMatrix * vec4( objectNormal, 0.0 ) ).xyz );',
  `\tvShine = ${SHINE_ATTRIBUTE};`,
  `\tvRoomLight = ${ROOM_LIGHT_ATTRIBUTE};`,
  `\tvRoomGlow = ${ROOM_GLOW_ATTRIBUTE};`,
].join('\n');

/** The ship's light at a corner, for the look "As in game" (ship-light.ts): by the corner, as the game lights a ship unless told otherwise. */
const SHIP_LIGHT_AT = [
  `\tvShipLight = shipLight( mvPosition.xyz, normalize( ( modelViewMatrix * vec4( objectNormal, 0.0 ) ).xyz ), ${SHINE_ATTRIBUTE}.x, ${SHINE_ATTRIBUTE}.y, ${ROOM_LIGHT_ATTRIBUTE}, ${ROOM_UP_ATTRIBUTE} );`,
  `\tvRoomGlow = ${ROOM_GLOW_ATTRIBUTE};`,
].join('\n');
/** An effect the light falls on, as damage is: over the painted color by its own alpha alone (OpenShoresMain@063e763 src/lib/graphics/resources/shaders/Sc.f.glsl:88-125, effectApply 1). */
const LIT_EFFECT_MIX = [
  '\tif ( effectOn > 0.5 && effectLit > 0.5 ) {',
  '\t\tvec4 litEffect = texture2D( effectMap, vEffUv );',
  '\t\tgameStored = mix( gameStored, litEffect.rgb, litEffect.a );',
  '\t}',
].join('\n');

/** `src` with `find` replaced once; a three upgrade that moves `find` stops here instead of drawing the faces wrong. */
function swap(src: string, find: string, put: string): string {
  if (!src.includes(find)) throw new Error(`PaintedMaterial: three's Lambert shader no longer holds ${JSON.stringify(find)}`);
  return src.replace(find, put);
}

/**
 * Lambert with paint and the game's light. The game mixes the paint over the texel before lighting:
 * mix(texel, paint.rgb, paint.a) (OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.f.glsl:79-81), in the
 * image's own (sRGB) values. three holds the texel decoded to linear, so it is encoded back, mixed and decoded again.
 * Alpha (and so the discard) stays the texel's times the opacity, as in the game.
 *
 * The view combines that colour with the light as the game does, in stored values (game-light.ts): the mixed colour is
 * kept encoded (S), the light L is the designer's, worked out at each corner from its stored normal and polish
 * (designer-light.ts, SHINE_ATTRIBUTE) and interpolated, and the result is min(S × min(mix(L, 1, selfIllum) +
 * glow, 1), 1), with selfIllum the face's self-illumination (the `selfIllumination` uniform) and glow its corner's glow
 * colour (GLOW_ATTRIBUTE), lifting the light toward white and adding to it before the multiply
 * (OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.v.glsl:63-70,
 * OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.f.glsl:79-89, 119-126). No emissive
 * term: the designer's draw glow is black (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:3189). The
 * result goes to three decoded, so its output encoding writes S × light back; tone mapping stays off. three's own
 * lights play no part: L is the game's, per corner, as the designer lights by default, and a back face is lit by its
 * stored normal, not a flipped one (OpenShoresMain@1c4a45c src/lib/graphics/resources/shaders/Sc.v.glsl:52-64).
 *
 * With `defines.DRYDOCK_PROBE` set (the parity check's probe copy, parity-pass.ts), the map is read at the vertex
 * attribute PROBE_UV_ATTRIBUTE at level 0 (textureLod, so no level the screen size picks), the paint mixed by the same
 * line, and the fragment is the same combination with the `probeLight` uniform (1 by default: the colour before
 * lighting) as L in place of three's lights, alpha 1, returned before any light, tone mapping or output conversion: in
 * stored values, written as is into a plain render target.
 *
 * A material made with `effect` (a look with a surface effect) also reads each corner's effect UV and intensity
 * (EFFECT_UV_ATTRIBUTE, EFFECT_INT_ATTRIBUTE) and mixes the frame in `effectMap` over the lit color (EFFECT_MIX); with no
 * frame (Off, or one not yet arrived) it draws as any other face. The probe copy leaves the effect out: the parity check's
 * colors are before lighting.
 *
 * With `aboard` set (ShipScene's copies while Preview runs) the light is the ship's own in place of the designer's: a program
 * of its own, so the others stay as they are to the letter.
 *
 * With `onShip` set (ShipScene's copies in the look "As in game") each corner has the light a finished ship gives it, by the
 * room it is in (ship-light.ts), a program of its own too.
 *
 * Every geometry drawn with it needs the paint attribute: a missing one reads (0, 0, 0, 1), full black paint. A missing
 * glow attribute reads black, no glow; a missing shine attribute reads 0, no specular. A subclass, not a hook set on a plain material, so clone() (X-Ray's copies, the
 * probe's copy) keeps it, with its own uniforms.
 */
export class PaintedMaterial extends THREE.MeshLambertMaterial {
  private readonly game = { selfIllum: { value: 0 }, probeLight: { value: 1 } };
  /**
   * The effect frame drawn now and whether there is one: uniform objects shared with every copy (clone, X-Ray's), so a
   * frame swapped here shows in them too, with no new material or program.
   */
  private fx = { map: { value: null as THREE.Texture | null }, on: { value: 0 }, lit: { value: 0 } };
  /**
   * Whether the faces drawn with this material have a surface effect (their look's): set before the first draw, it
   * gives them the effect's attributes and mix (their own program). A face whose effect is off is drawn as before.
   */
  effect = false;
  /** Lit as aboard the running ship (room-light.ts: sun, suit lamp, 6 blasts, 16 mod lights, room ambient scale). Set before the first draw; the geometry needs its two attributes then. */
  aboard = false;
  /** Lit as a finished ship is seen (ship-light.ts). Set before the first draw; the geometry needs a RoomLight's attributes then. */
  onShip = false;

  constructor(parameters?: THREE.MeshLambertMaterialParameters) {
    super(parameters);
    this.toneMapped = false;
    this.onBeforeCompile = (shader) => {
      const probe = this.probing();
      const fx = this.effect && !probe;
      const aboard = this.aboard && !probe;
      const onShip = this.onShip && !aboard && !probe;
      shader.uniforms.selfIllum = this.game.selfIllum;
      shader.uniforms.probeLight = this.game.probeLight;
      if (fx) {
        shader.uniforms.effectMap = this.fx.map;
        shader.uniforms.effectOn = this.fx.on;
        if (onShip) shader.uniforms.effectLit = this.fx.lit;
      }
      const fxVertex = fx ? `\nattribute vec2 ${EFFECT_UV_ATTRIBUTE};\nattribute float ${EFFECT_INT_ATTRIBUTE};\nvarying vec2 vEffUv;\nvarying float vEffInt;` : '';
      const fxCopy = fx ? `\n\tvEffUv = ${EFFECT_UV_ATTRIBUTE};\n\tvEffInt = ${EFFECT_INT_ATTRIBUTE};` : '';
      const fxFragment = fx ? `\nuniform sampler2D effectMap;\nuniform float effectOn;${onShip ? '\nuniform float effectLit;' : ''}\nvarying vec2 vEffUv;\nvarying float vEffInt;` : '';
      // The designer's lights: one set shared by every face material, placed before each draw (Viewport.render).
      if (!probe) Object.assign(shader.uniforms, aboard ? aboardUniforms() : onShip ? { ...designerLight(), ...shipUniforms() } : designerLight());
      const lightVars = probe ? '' : aboard ? `\nattribute vec2 ${SHINE_ATTRIBUTE};\n${ABOARD_VERTEX_GLSL}` : onShip ? `\nattribute vec2 ${SHINE_ATTRIBUTE};\n${SHIP_LIGHT_GLSL}` : `\nattribute vec2 ${SHINE_ATTRIBUTE};\nvarying vec3 vDesignerLight;\n${DESIGNER_LIGHT_GLSL}`;
      shader.vertexShader = swap(
        swap(
          shader.vertexShader,
          '#include <common>',
          `#include <common>\nattribute vec4 ${PAINT_ATTRIBUTE};\nvarying vec4 vPaint;\nattribute vec3 ${GLOW_ATTRIBUTE};\nvarying vec3 vGlow;${probe ? `\nattribute vec2 ${PROBE_UV_ATTRIBUTE};\nvarying vec2 vProbeUv;` : ''}${lightVars}${fxVertex}`,
        ),
        '#include <begin_vertex>',
        `#include <begin_vertex>\n\tvPaint = ${PAINT_ATTRIBUTE};\n\tvGlow = ${GLOW_ATTRIBUTE};${probe ? `\n\tvProbeUv = ${PROBE_UV_ATTRIBUTE};` : ''}${fxCopy}`,
      );
      if (!probe) shader.vertexShader = swap(shader.vertexShader, '#include <project_vertex>', `#include <project_vertex>\n${aboard ? ABOARD_LIGHT_AT : onShip ? SHIP_LIGHT_AT : DESIGNER_LIGHT_AT}`);
      let fs = swap(shader.fragmentShader, '#include <common>', `#include <common>\nvarying vec4 vPaint;\nvarying vec3 vGlow;\nuniform float selfIllum;${probe ? '\nuniform float probeLight;\nvarying vec2 vProbeUv;' : aboard ? `\n${ABOARD_LIGHT_GLSL}` : onShip ? `\n${SHIP_FRAGMENT_GLSL}` : '\nvarying vec3 vDesignerLight;'}${fxFragment}\n${GAME_LIGHT_GLSL}`);
      if (!probe) {
        fs = swap(fs, '#include <map_fragment>', `#include <map_fragment>\n${PAINT_MIX}`);
        fs = swap(fs, '#include <lights_lambert_fragment>', `${KEEP_STORED}\n${fx && onShip ? `${LIT_EFFECT_MIX}\n` : ''}#include <lights_lambert_fragment>`);
        // The designer's light at this pixel, interpolated from the corners, is the game's L; three's lights play no part.
        fs = swap(
          fs,
          'vec3 outgoingLight = reflectedLight.directDiffuse + reflectedLight.indirectDiffuse + totalEmissiveRadiance;',
          `vec3 gameLit = gameLight( gameStored, ${aboard ? 'aboardLight()' : onShip ? 'vShipLight' : 'vDesignerLight'}, selfIllum, vGlow );\n${aboard || onShip ? 'gameLit = min( gameLit + vRoomGlow, vec3( 1.0 ) );\n' : ''}${fx ? `${onShip ? EFFECT_MIX.replace('effectOn > 0.5', 'effectOn > 0.5 && effectLit < 0.5') : EFFECT_MIX}\n` : ''}${aboard ? 'gameLit = aboardDither( gameLit );\n' : ''}vec3 outgoingLight = sRGBTransferEOTF( vec4( gameLit, 1.0 ) ).rgb;`,
        );
        shader.fragmentShader = fs;
        return;
      }
      // three uploads an sRGB texture as SRGB8_ALPHA8, so textureLod gives the texel decoded, as map_fragment's read does.
      const read = '#ifdef USE_MAP\n\tdiffuseColor *= textureLod( map, vProbeUv, 0.0 );\n#endif';
      const out = '\tgl_FragColor = vec4( gameLight( gameStored, vec3( probeLight ), selfIllum, vGlow ), 1.0 );\n\treturn;';
      shader.fragmentShader = swap(fs, '#include <map_fragment>', `${read}\n${PAINT_MIX}\n${KEEP_STORED}\n${out}`);
    };
  }

  /** The face's self-illumination, 0 to 1: how far the light is lifted toward white (the game's glowSelfIllum.w). */
  get selfIllumination(): number {
    return this.game.selfIllum.value;
  }
  set selfIllumination(v: number) {
    this.game.selfIllum.value = v;
  }

  /** The probe copy's light factor, 0 to 1, each channel, in place of three's lights; 1 (the default) gives the colour before lighting. */
  get probeLight(): number {
    return this.game.probeLight.value;
  }
  set probeLight(v: number) {
    this.game.probeLight.value = v;
  }

  /**
   * The effect frame the faces show now (its texture's userData.file names it), or null for none: the frame changes by
   * swapping the uniform's texture, never the material. Only a material made with `effect` draws it.
   */
  get effectMap(): THREE.Texture | null {
    return this.fx.map.value;
  }
  set effectMap(t: THREE.Texture | null) {
    this.fx.map.value = t;
    this.fx.on.value = t ? 1 : 0;
  }
  /** Whether the light falls on the frame shown, as on damage. Only a ship in the look "As in game" shows such a one. */
  get effectLit(): boolean {
    return this.fx.lit.value > 0;
  }
  set effectLit(on: boolean) {
    this.fx.lit.value = on ? 1 : 0;
  }

  override copy(source: THREE.MeshLambertMaterial): this {
    super.copy(source);
    if (source instanceof PaintedMaterial) {
      this.selfIllumination = source.selfIllumination;
      this.probeLight = source.probeLight;
      this.effect = source.effect;
      this.aboard = source.aboard;
      this.onShip = source.onShip;
      this.fx = source.fx;
    }
    this.toneMapped = false;
    return this;
  }

  /** Whether this is the parity check's probe copy (defines.DRYDOCK_PROBE). */
  private probing(): boolean {
    return this.defines?.DRYDOCK_PROBE !== undefined;
  }

  override customProgramCacheKey(): string {
    if (this.probing()) return 'drydock-face-paint-probe';
    return `drydock-face-paint${this.aboard ? '-aboard' : this.onShip ? '-ship' : ''}${this.effect ? '-effect' : ''}`;
  }
}
