// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import type * as api from '@drydock-soh/core/api';
import {
  buildModelPackBuilderDraft,
  buildModelsJson,
  computeModelPackBytes,
  convertPartsToNodes,
  countModelPackTriangles,
  createDefaultModelPackDraft,
  importObjToNode,
  MODEL_PACK_MAX_NODES_PER_RIG,
  MODEL_PACK_MAX_RIGS,
  MODEL_PACK_MAX_TRIANGLES,
  parseModelPackDraft,
  validateModelPackDraft,
  type ModelPackDraft,
} from '../src/renderer/mods/model-pack-builder';
import { parseOsmm, serializeOsmm } from '../src/renderer/mods/osmm-mesh';
import type { ModelNodeDef, ModelRigDef } from '../src/shared/mods/protocol';

const MINIMAL_PNG = new Uint8Array([
  137, 80, 78, 71, 13, 10, 26, 10,
  0, 0, 0, 13, 73, 72, 68, 82,
  0, 0, 0, 1, 0, 0, 0, 1,
  8, 6, 0, 0, 0, 31, 21, 196, 137,
  0, 0, 0, 10, 73, 68, 65, 84,
  120, 156, 99, 0, 1, 0, 0, 5, 0, 1,
  13, 10, 45, 180,
  0, 0, 0, 0, 73, 69, 78, 68,
  174, 66, 96, 130,
]);

function makeOsmmWithTriangles(triCount: number): Uint8Array {
  // Use 3 shared vertices so even 100,000+ indexed triangles stay well under the 4 MB per-file cap.
  const positions = new Float32Array([
    0, 0, 0,
    1, 0, 0,
    0, 1, 0,
  ]);
  const normals = new Float32Array([
    0, 0, 1,
    0, 0, 1,
    0, 0, 1,
  ]);
  const uvs = new Float32Array([
    0, 0,
    1, 0,
    0, 1,
  ]);
  const indices = new Uint32Array(triCount * 3);
  for (let t = 0; t < triCount; t++) {
    const v = t * 3;
    indices[v] = 0;
    indices[v + 1] = 1;
    indices[v + 2] = 2;
  }
  return serializeOsmm({ positions, normals, uvs, indices });
}

function makeFakePart(name: string, offsetX: number): api.Part {
  return {
    id: 1,
    name,
    faces: [
      {
        attr: new Uint8Array([0]),
        tris: [
          [
            { pos: [offsetX, 0, 0], normal: [0, 0, 1], uv: [0, 0] },
            { pos: [offsetX + 2, 0, 0], normal: [0, 0, 1], uv: [1, 0] },
            { pos: [offsetX, 2, 0], normal: [0, 0, 1], uv: [0, 1] },
          ],
        ],
      },
    ],
  } as unknown as api.Part;
}

describe('model-pack-builder', () => {
  it('contains zero literal hex colors (theme.ts invariant)', () => {
    const srcPath = join(
      fileURLToPath(new URL('..', import.meta.url)),
      'src/renderer/mods/model-pack-builder.ts',
    );
    const src = readFileSync(srcPath, 'utf8');
    expect(/\b0x[0-9a-fA-F]{6}\b|#[0-9a-fA-F]{3}(?:[0-9a-fA-F]{3})?\b/.test(src)).toBe(false);
  });

  it('rejects hyphenated rig IDs (Review Focus #5) and accepts underscore IDs', () => {
    const draft = createDefaultModelPackDraft();
    draft.rigs = [{ id: 'warp-core', name: 'Warp Core', nodes: [{ name: 'root' }] }];
    const errs = validateModelPackDraft(draft);
    expect(errs.some((e) => e.includes('warp-core') && e.toLowerCase().includes('hyphen'))).toBe(true);

    draft.rigs = [{ id: 'warp_core', name: 'Warp Core', nodes: [{ name: 'root' }] }];
    expect(validateModelPackDraft(draft)).toEqual([]);
  });

  it('enforces the 200,000 triangle cap across unique referenced OSMM meshes', () => {
    const draft = createDefaultModelPackDraft();
    // 100,001 + 100,000 = 200,001 triangles > cap
    const m1 = makeOsmmWithTriangles(100_001);
    const m2 = makeOsmmWithTriangles(100_000);
    draft.meshes['part_a.osmm'] = m1;
    draft.meshes['part_b.osmm'] = m2;
    draft.rigs = [
      {
        id: 'heavy_rig',
        name: 'Heavy Rig',
        nodes: [
          { name: 'a', mesh: 'part_a.osmm' },
          { name: 'b', parent: 'a', mesh: 'part_b.osmm' },
        ],
      },
    ];
    expect(countModelPackTriangles(draft)).toBe(MODEL_PACK_MAX_TRIANGLES + 1);
    const errs = validateModelPackDraft(draft);
    expect(errs.some((e) => e.includes('200,000'))).toBe(true);

    // Sharing the same 100,000-tri mesh across 3 nodes counts once (matching main/mods.ts).
    draft.meshes['part_a.osmm'] = m2;
    draft.rigs[0] = {
      ...draft.rigs[0]!,
      nodes: [
        { name: 'a', mesh: 'part_a.osmm' },
        { name: 'b', parent: 'a', mesh: 'part_a.osmm' },
        { name: 'c', parent: 'b', mesh: 'part_a.osmm' },
      ],
    };
    expect(countModelPackTriangles(draft)).toBe(100_000);
    expect(validateModelPackDraft(draft)).toEqual([]);
  });

  it('enforces max 64 rigs and max 64 nodes per rig', () => {
    const draft = createDefaultModelPackDraft();
    const rigs: ModelRigDef[] = [];
    for (let i = 0; i < MODEL_PACK_MAX_RIGS + 1; i++) {
      rigs.push({ id: `rig_${i}`, nodes: [{ name: 'root' }] });
    }
    draft.rigs = rigs;
    expect(validateModelPackDraft(draft).some((e) => e.includes(`${MODEL_PACK_MAX_RIGS} rigs`))).toBe(true);

    const nodes: ModelNodeDef[] = [];
    for (let i = 0; i < MODEL_PACK_MAX_NODES_PER_RIG + 1; i++) {
      nodes.push({ name: `n_${i}` });
    }
    draft.rigs = [{ id: 'crowded_rig', nodes }];
    expect(validateModelPackDraft(draft).some((e) => e.includes(`${MODEL_PACK_MAX_NODES_PER_RIG} nodes`))).toBe(true);
  });

  it('serializes node hierarchy, pivot, emissive, double_sided, motion, and light 1:1 with models.schema.json', () => {
    const draft = createDefaultModelPackDraft();
    draft.meshes['body.osmm'] = makeOsmmWithTriangles(2);
    draft.meshes['rotor.osmm'] = makeOsmmWithTriangles(4);
    draft.textures['hull.png'] = MINIMAL_PNG;
    draft.rigs = [
      {
        id: 'warp_core',
        name: 'Warp Core',
        nodes: [
          {
            name: 'base',
            mesh: 'body.osmm',
            texture: 'hull.png',
            offset: [0, 0, 0],
            pivot: 'lo',
            emissive: 1.5,
            double_sided: true,
          },
          {
            name: 'spinner',
            parent: 'base',
            mesh: 'rotor.osmm',
            offset: [0, 0, 4],
            pivot: 'c',
            motion: { kind: 'spin', axis: 'z', speed: 90, range: 0, trigger: 'pwr' },
            light: { color: '33ccff', range_ft: 18, behavior: 'pulse', cone_deg: 45 },
          },
        ],
      },
    ];

    expect(validateModelPackDraft(draft)).toEqual([]);
    const parsedJson = JSON.parse(buildModelsJson(draft)) as { rigs: ModelRigDef[] };
    expect(parsedJson.rigs).toHaveLength(1);
    expect(parsedJson.rigs[0]!.nodes[1]).toEqual({
      name: 'spinner',
      parent: 'base',
      mesh: 'rotor.osmm',
      offset: [0, 0, 4],
      pivot: 'c',
      motion: { kind: 'spin', axis: 'z', speed: 90, range: 0, trigger: 'pwr' },
      light: { color: '33ccff', range_ft: 18, behavior: 'pulse', cone_deg: 45 },
    });
    expect(computeModelPackBytes(draft)).toBeGreaterThan(MINIMAL_PNG.byteLength);
  });

  it('rejects parent cycles and missing parents', () => {
    const draft = createDefaultModelPackDraft();
    draft.rigs = [
      {
        id: 'bad_tree',
        nodes: [
          { name: 'a', parent: 'b' },
          { name: 'b', parent: 'a' },
        ],
      },
    ];
    expect(validateModelPackDraft(draft).some((e) => e.toLowerCase().includes('cycle'))).toBe(true);

    draft.rigs = [
      {
        id: 'bad_parent',
        nodes: [{ name: 'a', parent: 'ghost' }],
      },
    ];
    expect(validateModelPackDraft(draft).some((e) => e.includes('ghost'))).toBe(true);
  });

  it('imports Wavefront .obj text into an OSMM v1 rig node', () => {
    const obj = [
      'v 0 0 0',
      'v 2 0 0',
      'v 2 2 0',
      'v 0 2 0',
      'vt 0 0',
      'vt 1 0',
      'vt 1 1',
      'vt 0 1',
      'f 1/1 2/2 3/3 4/4',
    ].join('\n');
    const imported = importObjToNode(obj, 'Solar Panel.obj', {}, []);
    expect(imported.fileName).toBe('solar_panel.osmm');
    expect(imported.node.mesh).toBe('solar_panel.osmm');
    expect(imported.mesh.triangleCount).toBe(2);
    const reparsed = parseOsmm(imported.osmmBytes);
    expect(reparsed.triangleCount).toBe(2);
  });

  it('converts selected Drydock ship parts into OSMM v1 nodes with relative offsets', () => {
    const { results, skipped } = convertPartsToNodes(
      [makeFakePart('Wing L', -4), makeFakePart('Wing R', 4), { invalid: true }],
      {},
      [],
    );
    expect(skipped).toBe(1);
    expect(results).toHaveLength(2);
    expect(results[0]!.node.offset![0]).toBeLessThan(0);
    expect(results[1]!.node.offset![0]).toBeGreaterThan(0);
    expect(parseOsmm(results[0]!.osmmBytes).triangleCount).toBe(1);
  });

  it('round-trips Open Existing Pack (models.json + .osmm + .png) cleanly', () => {
    const original: ModelPackDraft = {
      meta: {
        id: 'stationprops',
        name: 'Station Props',
        version: '1.2.3',
        description: 'Round-trip test pack.',
      },
      rigs: [
        {
          id: 'beacon_tower',
          name: 'Beacon Tower',
          nodes: [
            {
              name: 'mast',
              mesh: 'mast.osmm',
              texture: 'paint.png',
              offset: [0, 0, 0],
              pivot: 'lo',
              emissive: 0.5,
              double_sided: false,
            },
            {
              name: 'lamp',
              parent: 'mast',
              mesh: 'lamp.osmm',
              offset: [0, 0, 6],
              pivot: 'hi',
              motion: { kind: 'hinge', axis: 'x', speed: 0.5, range: 30, trigger: 'alert' },
              light: { color: 'ff6622', range_ft: 24, behavior: 'alert', cone_deg: 35 },
            },
          ],
        },
      ],
      meshes: {
        'mast.osmm': makeOsmmWithTriangles(3),
        'lamp.osmm': makeOsmmWithTriangles(2),
      },
      textures: {
        'paint.png': MINIMAL_PNG,
      },
    };

    const packed = buildModelPackBuilderDraft(original);
    const reopened = parseModelPackDraft(packed);
    expect(reopened.errors).toEqual([]);
    expect(reopened.draft.meta).toEqual(original.meta);
    expect(reopened.draft.rigs).toEqual(original.rigs);
    expect(Object.keys(reopened.draft.meshes).sort()).toEqual(['lamp.osmm', 'mast.osmm']);
    expect(Object.keys(reopened.draft.textures)).toEqual(['paint.png']);
    expect(reopened.draft.meshes['mast.osmm']).toEqual(original.meshes['mast.osmm']);
    expect(reopened.draft.textures['paint.png']).toEqual(original.textures['paint.png']);
  });
});
