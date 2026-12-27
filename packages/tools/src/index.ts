// SPDX-License-Identifier: MIT
// @drydock-soh/tools: Drydock's Claude tools over the core's curated api (@drydock-soh/core/api only), for a host to
// serve. The host makes a Session with its file access and passes it to each tool's handler.
import { copyPartsTools } from './tools/copy-parts';
import { editTools } from './tools/edits';
import { fileTools } from './tools/file';
import { gearTools } from './tools/gear';
import { guideTools } from './tools/guide';
import { handTools } from './tools/hands';
import { helpTool } from './tools/help';
import { hideElementTools } from './tools/hide-elements';
import { inspectTools } from './tools/inspect';
import { thingTools } from './tools/things';
import { interiorTools } from './tools/interior';
import { jointTools } from './tools/joints';
import { linkTools } from './tools/links';
import { measurePictureTools } from './tools/measure-picture';
import { propTools } from './tools/props';
import { drawTools } from './tools/draw';
import { paintTools } from './tools/paint';
import { partNameTools } from './tools/part-names';
import { pipelineTools } from './tools/pipeline';
import { previewTools } from './tools/preview';
import { referenceTools } from './tools/references';
import { roomTools } from './tools/rooms';
import { sampleTools } from './tools/sample';
import { contentsTools } from './tools/contents';
import { scriptTools } from './tools/script';
import { seeTools } from './tools/see';
import { symmetryTools } from './tools/symmetry';
import { systemsTools } from './tools/systems';
import { turretTools } from './tools/turrets';
import { sheetTools } from './tools/sheets';
import { surfaceTools } from './tools/surface';
import { useTools } from './tools/uses';
import { uvTools } from './tools/uvs';
import { viewTools } from './tools/view';
import { hinting } from './hints';
import { takingRoom } from './make-room';
import { toolName } from './names';
import type { ToolDef } from './tool';

export { nodePort, startCheckWorker } from './worker/check-worker';
export { companionPathOf } from '@drydock-soh/core/api';
export { deviceName, FileRefused, networkOrDevicePath, rootedFiles, setAside, type FileAccess } from './files';
export { CompanionCopies, copiesIn, drydockFolder, keepTakenOut, NOTES_UNREAD, splitSoh, withBlock, withCompanion, withPlaces, type CompanionCopy, type CopyListed, type SohFile, type TakenOut } from './companion-inside';
export { FONT_MAX_BYTES, fontFileFor, fontNameOf, fontsMissingNote, fontsNamed, giveFont, libraryFiles, readFonts, storeFonts, tryFont, type FontGiven, type FontNamed, type FontsStored } from './layer-files';
export { hashOf, layerProblem, storeLayers, type LayerKept, type LayersStored, type LayerStored, type LayerWrite, type StoreLayersOptions } from './layer-files';
export { rebaseRefs, refFor, strandedRefs } from './library-refs';
export { readSketch, SKETCH_LIMIT_BYTES, storedFileName, type SketchMiss } from './sketch-files';
export { COMPANION_WORDS, describeChange, OpenedAnother, Session, type WindowView } from './session';
export { HandEdits, type StepOwner } from './hand-edits';
export { objectSchema, readInput, ToolRefused, type JsonSchema, type ToolDef, type ToolResult } from './tool';
export { jointTools } from './tools/joints';
export { roomTools } from './tools/rooms';
export { sampleTools } from './tools/sample';
export { useTools } from './tools/uses';
export { copyPartsTools } from './tools/copy-parts';
export { editTools } from './tools/edits';
export { COPY_NEEDS_PATH, fileTools } from './tools/file';
export { gearTools } from './tools/gear';
export { guideTools } from './tools/guide';
export { helpTool } from './tools/help';
export { hideElementTools } from './tools/hide-elements';
export { inspectTools } from './tools/inspect';
export { thingTools } from './tools/things';
export { interiorTools } from './tools/interior';
export { linkTools } from './tools/links';
export { measurePictureTools } from './tools/measure-picture';
export { propTools } from './tools/props';
export { drawTools } from './tools/draw';
export { paintTools } from './tools/paint';
export { partNameTools } from './tools/part-names';
export { pipelineTools } from './tools/pipeline';
export { previewTools } from './tools/preview';
export { inlineRefs, listedTool, shortSchema, wholeNotation, type ListedTool } from './listing';
export { planeLine, referenceTools, urlArgs } from './tools/references';
export { runScript, scriptTools, ScriptFailed, type RunScriptInput, type RunScriptResult } from './tools/script';
export { SCRIPT_LIMITS, type ScriptLimits } from './sandbox/run';
export { seeTools } from './tools/see';
export { symmetryTools } from './tools/symmetry';
export { systemsTools } from './tools/systems';
export { turretTools } from './tools/turrets';
export { sheetTools } from './tools/sheets';
export { surfaceTools } from './tools/surface';
export { uvTools } from './tools/uvs';
export { librarySources, surfaceSources, TEXTURE_FOLDER } from './surface-sources';
export { viewTools } from './tools/view';

export { coreName, NAMES, scriptName, toolName } from './names';

/** The tool under the name it is listed by; its family's array, above, keeps the one its code says. */
const renamed = (t: ToolDef): ToolDef => (toolName(t.name) === t.name ? t : { ...t, name: toolName(t.name) });

/** Every tool, in the order a host lists them. A host with a window (the app) lists viewTools after them. */
export const tools: readonly ToolDef[] = Object.freeze([...[...fileTools, ...inspectTools, ...sampleTools, ...interiorTools, ...roomTools, ...handTools, ...contentsTools, ...jointTools, ...useTools, ...seeTools, ...editTools, ...thingTools, ...copyPartsTools, ...pipelineTools, ...surfaceTools, ...paintTools, ...sheetTools, ...drawTools, ...uvTools, ...measurePictureTools, ...referenceTools, ...symmetryTools, ...systemsTools, ...gearTools, ...turretTools, ...linkTools, ...propTools, ...partNameTools, ...hideElementTools, ...previewTools, ...scriptTools, ...guideTools].map(takingRoom).map(renamed).map(hinting), helpTool(() => [...tools, ...viewTools])]);
