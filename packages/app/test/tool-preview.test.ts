// SPDX-License-Identifier: MIT
// The hull tools' preview in the 3D view: the worker's answer drawn as meshes, the originals hidden while it shows.
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import { ToolPreview } from '../src/renderer/view/tool-preview';

/** One triangle's buffers, moved `dx` along x. */
const part = (id: number, dx: number) => ({
  id,
  positions: new Float32Array([dx, 0, 0, dx + 1, 0, 0, dx, 1, 0]),
  normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
});
const answer = (parts: ReturnType<typeof part>[], removed: number[] = []) => ({ ok: true as const, parts, removed, added: [], notes: [], triangles: parts.length });

describe('ToolPreview', () => {
  it('ToolPreview draws one mesh per part and clears on null', () => {
    const p = new ToolPreview();
    p.show(answer([part(1, 0), part(2, 5)]));
    const meshes = p.group.children as THREE.Mesh[];
    expect(meshes).toHaveLength(2);
    expect(meshes.every((m) => m instanceof THREE.Mesh)).toBe(true);
    expect(meshes.map((m) => m.userData.partId)).toEqual([1, 2]);
    let disposed = 0;
    for (const m of meshes) m.traverse((o) => (o as THREE.Mesh).geometry?.addEventListener('dispose', () => disposed++));
    p.show(null);
    expect(p.group.children).toHaveLength(0);
    // Each mesh's faces and its accent edges.
    expect(disposed).toBe(4);
    p.dispose();
  });

  it('the edges are the accent at 70 %, over untextured faces', () => {
    const p = new ToolPreview();
    p.show(answer([part(1, 0)]));
    const mesh = p.group.children[0] as THREE.Mesh;
    expect(mesh.material).toBeInstanceOf(THREE.MeshLambertMaterial);
    expect((mesh.material as THREE.MeshLambertMaterial).map).toBeNull();
    const lines = mesh.children[0] as THREE.LineSegments;
    expect(lines).toBeInstanceOf(THREE.LineSegments);
    expect((lines.material as THREE.LineBasicMaterial).opacity).toBeCloseTo(0.7, 6);
    p.dispose();
  });

  it("is clipped by the scene's clip planes as they are when it shows, faces and edges", () => {
    let planes: THREE.Plane[] = [new THREE.Plane(new THREE.Vector3(1, 0, 0), 0)];
    const p = new ToolPreview(() => {}, () => planes);
    p.show(answer([part(1, 0)]));
    const mesh = p.group.children[0] as THREE.Mesh;
    const lines = mesh.children[0] as THREE.LineSegments;
    expect((mesh.material as THREE.Material).clippingPlanes).toEqual(planes);
    expect((lines.material as THREE.Material).clippingPlanes).toEqual(planes);
    // No cut: nothing clips it.
    planes = [];
    p.show(answer([part(1, 0)]));
    expect(((p.group.children[0] as THREE.Mesh).material as THREE.Material).clippingPlanes ?? []).toEqual([]);
    p.dispose();
  });

  it('hides the originals of the changed and removed parts while it shows, and shows them again on null', () => {
    const hidden: (readonly number[] | null)[] = [];
    const p = new ToolPreview((ids) => hidden.push(ids));
    p.show(answer([part(1, 0), { id: 4, positions: new Float32Array(0), normals: new Float32Array(0) }], [3]));
    // A part left showing nothing has no mesh, and its original is hidden too.
    expect(p.group.children).toHaveLength(1);
    expect(hidden.at(-1)).toEqual([1, 4, 3]);
    p.show(null);
    expect(hidden.at(-1)).toBeNull();
    p.dispose();
  });

  it("draws the side a trim takes away shaded: the ship's own drawing of the part, clipped to the normal side, left undisposed", () => {
    const shipMesh = new THREE.Mesh(new THREE.BoxGeometry(2, 2, 2), new THREE.MeshBasicMaterial());
    shipMesh.position.set(3, 0, 0);
    const cut = new THREE.Plane(new THREE.Vector3(0, 0, 1), 0);
    const p = new ToolPreview(() => {}, () => [cut], (id) => (id === 1 ? shipMesh : null));
    p.show(answer([part(1, 0)]), { point: [0, 0, 0.5], normal: [2, 0, 0] });
    expect(p.group.children).toHaveLength(2);
    const shaded = p.group.children[1] as THREE.Mesh;
    expect(shaded.geometry).toBe(shipMesh.geometry);
    expect(shaded.matrix.elements[12]).toBe(3);
    const mat = shaded.material as THREE.MeshBasicMaterial;
    expect(mat.transparent).toBe(true);
    expect(mat.opacity).toBeLessThan(0.5);
    // Kept where x ≥ 0 (the side the normal points to), and clipped by the view's own planes too
    const [side, view] = mat.clippingPlanes!;
    expect(side!.distanceToPoint(new THREE.Vector3(1, 0, 0))).toBeGreaterThan(0);
    expect(side!.distanceToPoint(new THREE.Vector3(-1, 0, 0))).toBeLessThan(0);
    expect(view).toBe(cut);
    let disposed = false;
    shipMesh.geometry.addEventListener('dispose', () => (disposed = true));
    // No shade: no shaded mesh; the ship's geometry is never disposed by the preview
    p.show(answer([part(1, 0)]));
    expect(p.group.children).toHaveLength(1);
    p.show(null);
    expect(disposed).toBe(false);
    p.dispose();
  });

  it("gives the extent of the parts it draws, rounded, leaving out the shaded side; null while it shows nothing", () => {
    const shipMesh = new THREE.Mesh(new THREE.BoxGeometry(20, 20, 20), new THREE.MeshBasicMaterial());
    const p = new ToolPreview(() => {}, () => [], () => shipMesh);
    expect(p.extent()).toBeNull();
    p.show(answer([part(1, 0), part(2, 5.00001)]), { point: [0, 0, 0], normal: [1, 0, 0] });
    expect(p.extent()).toBe('[[0,0,0],[6,1,0]]');
    p.show(answer([part(1, -2)]));
    expect(p.extent()).toBe('[[-2,0,0],[-1,1,0]]');
    p.show(null);
    expect(p.extent()).toBeNull();
    p.dispose();
  });
});
