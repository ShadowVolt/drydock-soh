// SPDX-License-Identifier: MIT
// hide_elements: Claude's edit-mode Hide and Show on one Hull or Mesh part, the same companion edit the user's H and
// Alt+H make (core's hideFaces and showFaces), in the same undo history. The faces hidden are kept in the design's
// companion file; the game has no flag for them, so the design itself is not changed. A companion edit, as the interior
// tools' are (companionTool).
//
// Prior art: Blender's edit-mode Hide (H) and Reveal (Alt+H); hiding a vertex or an edge hides the faces using it.
import { EDIT_DOCS, hideFaces, showFaces, type MeshElements } from '@drydock-soh/core/api';
import { questions } from '../questions';
import { ToolRefused, withoutExtensions, type JsonSchema, type ToolDef } from '../tool';
import { companionTool } from './companion-tool';

const hideElementsTool = companionTool(
  'hide_elements',
  "Hides faces of a Hull or Mesh part in the app's edit mode, as the user's H does, or shows them all again, as Alt+H does. Points hide every face using one, edges every face using one, faces themselves; a triangle shown with another as one quad goes with it. Hidden faces can't be picked in edit mode; object mode, the checks and the game still see every face. Give elements to hide, or show_all: true to show the part's hidden faces, not both. A face whose corners an edit moves shows again.",
  {
    part: { type: 'integer', required: true, description: 'the Hull or Mesh part, by id' },
    elements: { type: 'object', schema: withoutExtensions(EDIT_DOCS.deleteElements.params.elements as JsonSchema), description: 'the points, edges or faces whose faces to hide' },
    show_all: { type: 'boolean', description: "true shows every hidden face of the part again" },
  },
  (v, s) => {
    const part = v.part as number;
    const show = v.show_all === true;
    if (show === (v.elements !== undefined)) throw new ToolRefused('hide_elements: give elements to hide, or show_all: true to show them, not both');
    if (show) return showFaces(part);
    // Each face as its corners, as the page gives them: the welded view's points of the face.
    const faces = questions.facePoints(s.requireDoc('hide_elements').design, part, v.elements as MeshElements);
    if (!faces) throw new ToolRefused(`hide_elements: there is no part ${part}`);
    return hideFaces(part, faces);
  },
  { oneLine: true },
);

/** The edit-mode hiding tools. */
export const hideElementTools: readonly ToolDef[] = Object.freeze([hideElementsTool]);
