// SPDX-License-Identifier: MIT
// The game's light combination as a GLSL chunk for the view's face material (painted-material.ts). The game multiplies
// a face's stored color (the texel with the paint mixed over it, in the image's own values) by a light factor: the
// light lifted toward white by the face's self-illumination, the corner's glow color added, at most 1
// (OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.v.glsl:63-70; per pixel,
// OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.f.glsl:79-89), then adds the draw's own glow, which the
// designer sets to black (OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.f.glsl:119-126;
// OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:3189). Core's port is litFaceColour. No DOM.

/** The vertex attribute holding each corner's glow color, r, g, b 0 to 1 (api.cornerGlow of the corner's extra bytes). */
export const GLOW_ATTRIBUTE = 'glow';

/**
 * The GLSL put after three's lighting: with the mixed color kept in stored values (S) and three's lights run on a white
 * surface (L, per channel), the stored result is min(S × min(mix(L, 1, selfIllum) + vGlow, 1), 1)
 * (OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.v.glsl:63-70,
 * OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.f.glsl:79-89, 119-126), handed to
 * three as sRGBTransferEOTF of it so the output encoding gives it back. No emissive term.
 */
export const GAME_LIGHT_GLSL = [
  'vec3 gameLight( vec3 stored, vec3 light, float selfIllum, vec3 glow ) {',
  '\tvec3 lit = min( mix( light, vec3( 1.0 ), selfIllum ) + glow, vec3( 1.0 ) );',
  '\treturn min( stored * lit, vec3( 1.0 ) );',
  '}',
].join('\n');
