// SPDX-License-Identifier: MIT
// The view lights a design with the game designer's lights (designer-light.ts): core's three suns, fixed in the
// design's frame, and an ambient toward the eye (OpenShoresMain@1c4a45c
// src/lib/atom/entities/design/dadesignbase.cpp:72-95; OpenShoresMain@1c4a45c
// src/lib/atom/entities/design/dadesigner.cpp:4550-4557). No WebGL
// in Node: the suns' eye-space places are checked here, and the smoke's light parity case draws them on the GPU.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { designerLight, DesignerRig, placeDesignerLight } from '../src/renderer/view/designer-light';
import { applyOrbit, type Orbit } from '../src/renderer/view/camera-math';

/** Each sun's diffuse share, N·L, at design point `p` with design normal `n`, worked out in the eye space the uniforms are in. */
function sunShares(root: THREE.Object3D, cam: THREE.Camera, p: THREE.Vector3, n: THREE.Vector3): number[] {
  root.updateMatrixWorld();
  placeDesignerLight(designerLight(), root.matrixWorld, cam.matrixWorldInverse);
  const mv = new THREE.Matrix4().multiplyMatrices(cam.matrixWorldInverse, root.matrixWorld);
  const P = p.clone().applyMatrix4(mv);
  const N = n.clone().transformDirection(mv);
  return designerLight().dlSunPos.value.map((s) => N.dot(s.clone().sub(P).normalize()));
}

function camera(o: Orbit): THREE.PerspectiveCamera {
  const c = new THREE.PerspectiveCamera();
  applyOrbit(c, o, 1.5);
  return c;
}

describe("the designer's lights in the view", () => {
  it("holds core's suns and ambient", () => {
    const l = api.editLights();
    expect(designerLight().dlSunColour.value.map((v) => v.toArray())).toEqual(l.suns.map((s) => [...s.colour]));
    expect(designerLight().dlSunAtten.value).toEqual(l.suns.map((s) => s.attenuation));
    expect(designerLight().dlSunRadius.value).toEqual(l.suns.map((s) => s.radius));
    expect(designerLight().dlAmbient.value.toArray()).toEqual([...l.ambient]);
  });

  it("a face's sun light stays the same as the camera orbits, and changes when the ship turns relative to the suns", () => {
    const root = new THREE.Group();
    const p = new THREE.Vector3(30, 4, 10), n = new THREE.Vector3(1, 0, 0);
    const target: api.Vec3 = [28, 0, 10];
    const a = sunShares(root, camera({ target, distance: 60, yaw: 0.8, pitch: 0.4, ortho: false }), p, n);
    for (const o of [{ yaw: Math.PI - 0.8, pitch: 0.4 }, { yaw: 2.9, pitch: -0.6 }, { yaw: -1.2, pitch: 1.1 }]) {
      const b = sunShares(root, camera({ target, distance: 60, ortho: false, ...o }), p, n);
      b.forEach((x, i) => expect(x, `sun ${i} at yaw ${o.yaw}`).toBeCloseTo(a[i]!, 5));
    }
    // The same shares as core's design-space suns.
    const want = api.editLights().suns.map((s) => {
      const to = new THREE.Vector3(...s.pos).sub(p).normalize();
      return n.dot(to);
    });
    a.forEach((x, i) => expect(x).toBeCloseTo(want[i]!, 5));
    // The ship turned half about Z: the suns stay with the design's frame, so the face's shares are the ones its
    // design normal had all along, and different from those of the world direction it now faces.
    root.rotation.z = Math.PI;
    const turned = sunShares(root, camera({ target, distance: 60, yaw: 0.8, pitch: 0.4, ortho: false }), p, n);
    turned.forEach((x, i) => expect(x).toBeCloseTo(a[i]!, 5));
    const facingBack = sunShares(new THREE.Group(), camera({ target, distance: 60, yaw: 0.8, pitch: 0.4, ortho: false }), p, new THREE.Vector3(-1, 0, 0));
    expect(Math.max(...facingBack.map((x, i) => Math.abs(x - a[i]!)))).toBeGreaterThan(0.1);
  });

  it("three's own lights for the previews: the suns from the design's frame at π times their linear color, the sky toward the eye", () => {
    const rig = new DesignerRig();
    const root = new THREE.Matrix4().makeRotationZ(Math.PI / 2);
    rig.place(root, [0, -1, 0]);
    const suns = rig.group.children.filter((c): c is THREE.DirectionalLight => c instanceof THREE.DirectionalLight);
    const sky = rig.group.children.find((c): c is THREE.HemisphereLight => c instanceof THREE.HemisphereLight)!;
    const l = api.editLights();
    expect(suns).toHaveLength(3);
    suns.forEach((s, i) => {
      expect(s.intensity).toBeCloseTo(Math.PI, 12);
      // Linear values, as given: 220/255, not its sRGB decoding.
      expect(s.color.r).toBeCloseTo(l.suns[i]!.colour[0], 6);
      const dir = s.position.clone().sub(s.target.position).normalize();
      const want = new THREE.Vector3(...l.suns[i]!.pos).applyMatrix4(root).normalize();
      expect(dir.distanceTo(want)).toBeLessThan(1e-9);
    });
    expect(sky.intensity).toBeCloseTo(Math.PI, 12);
    expect(sky.color.r).toBeCloseTo(l.ambient[0], 6);
    expect(sky.groundColor.getHex()).toBe(0);
    expect(sky.position.toArray()).toEqual([0, -1, 0]);
  });
});
