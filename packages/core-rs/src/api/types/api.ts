// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { EditDoc as CoreEditDoc, ParamSchema as CoreParamSchema } from './api/edit-docs';
import type { MeasureFacts as CoreMeasureFacts } from './api/measure';
import type { ScreenOptionBag, TextureKindName, TextureOptionsByKind } from './api/option-bags';
import type { AtlasMarkSpec as CoreAtlasMarkSpec, AtlasMaterialSpec as CoreAtlasMaterialSpec } from './api/texture-specs';
import type { CrewSpot as CoreCrewSpot, CrewSpotKind as CoreCrewSpotKind } from './build/crew-spots';
import type { DoorAddedPart as CoreDoorAddedPart, DoorDefaults as CoreDoorDefaults, MakeDoorOptions as CoreMakeDoorOptions } from './build/door-builder';
import type { DoorMotion as CoreDoorMotion } from './build/door-motion';
import type { DoorAt as CoreDoorAt, DoorBetweenOptions as CoreDoorBetweenOptions } from './build/doors';
import type { DoorSide as CoreDoorSide } from './build/doorway';
import type { FinalizeResult as CoreFinalizeResult, FinalizeStep as CoreFinalizeStep } from './build/finalize';
import type { FitReport as CoreFitReport } from './build/fit';
import type { ArraySpec as ArraySpec_ } from './build/hull/array';
import type { BevelOptions as BevelOptions_ } from './build/hull/bevel/common';
import type { EdgeSelector as EdgeSelector_ } from './build/hull/bevel/select';
import type { BooleanMode as BooleanMode_, BooleanOptions as BooleanOptions_, BooleanResult as BooleanResult_ } from './build/hull/boolean';
import type { BridgeEndFaces as BridgeEndFaces_, BridgeOptions as BridgeOptions_ } from './build/hull/bridge';
import type { Decimated as Decimated_ } from './build/hull/decimate';
import type { DeformRange as DeformRange_, DeformSpec as DeformSpec_, Deformed as Deformed_ } from './build/hull/deform';
import type { BridgeEnd as CoreBridgeEnd, DecimatePartsOptions as CoreDecimatePartsOptions } from './build/hull/edits';
import type { MeshElements as MeshElements_, MeshTopology as MeshTopology_ } from './build/hull/elements';
import type { FilletOptions as CoreFilletOptions } from './build/hull/fillet-trim';
import type { Frame as HullFrame } from './build/hull/frames';
import type { InsetOptions as InsetOptions_ } from './build/hull/inset';
import type { SeparateHow as CoreSeparateHow } from './build/hull/join';
import type { SectionLoftSpec as SectionLoftSpec_ } from './build/hull/loft';
import type { LoopCutOptions as LoopCutOptions_ } from './build/hull/loop-cut';
import type { MergeAt as MergeAt_ } from './build/hull/merge';
import type { MergeFlatOptions as MergeFlatOptions_, MergedFlat as MergedFlat_ } from './build/hull/merge-flat';
import type { MirrorPlane as MirrorPlane_ } from './build/hull/mirror';
import type { Falloff as Falloff_ } from './build/hull/falloff';
import type { KnifeCut as KnifeCut_, KnifeLine as KnifeLine_ } from './build/hull/knife';
import type { MoveElementsOptions as MoveElementsOptions_ } from './build/hull/move-elements';
import type { SlideOptions as SlideOptions_ } from './build/hull/slide';
import type { PlateSpec as PlateSpec_ } from './build/hull/plate-patch';
import type { ProfileBend as ProfileBend_, ProfileSpec as ProfileSpec_ } from './build/hull/profiles';
import type { PushPullOptions as PushPullOptions_ } from './build/hull/push-pull';
import type { EdgeRef as EdgeRef_, FaceSelector as FaceSelector_ } from './build/hull/select';
import type { ShellOptions as ShellOptions_, Shelled as Shelled_ } from './build/hull/shell';
import type { SimilarBy as SimilarBy_ } from './build/hull/similar';
import type { Plane as Plane_, SliceOptions as SliceOptions_, Sliced as Sliced_ } from './build/hull/slice';
import type { CreaseEdge as CreaseEdge_, SubdivideOptions as SubdivideOptions_ } from './build/hull/subdivide';
import type { Symmetrized as Symmetrized_, SymmetryLink as SymmetryLink_, SymmetrySpec as SymmetrySpec_ } from './build/hull/symmetry';
import type { KitPiece as CoreKitPiece, KitPlacement as CoreKitPlacement } from './build/kit';
import type { LiftStopSpec as CoreLiftStopSpec } from './build/lifts';
import type { NewPartOptions as CoreNewPartOptions, PartGeometry as CorePartGeometry } from './build/new-part';
import type { OffsetFound as CoreOffsetFound, OffsetSearch as CoreOffsetSearch } from './build/offset-search';
import type { PartModule as CorePartModule } from './build/part-modules';
import type {
  LibraryInput as CoreLibraryInput, PlacedRooms as CorePlacedRooms, PlacingCost as CorePlacingCost, PropListing as CorePropListing, PropPlacement as CorePropPlacement,
} from './build/place-props';
import type { PartOverride as CorePartOverride, PropTarget as CorePropTarget } from './build/prop-overrides';
import type { PropPartType as CorePropPartType, PropRole as CorePropRole } from './build/prop-part-types';
import type { PropStatus as CorePropStatus } from './build/prop-status';
import type { BoardingRampSpec as CoreBoardingRampSpec } from './build/ramp';
import type { OwnedState as CoreOwnedState } from './build/room-owned';
import type { RoomOptions as CoreRoomOptions } from './build/rooms';
import type { Vec2 as Vec2_, WedgeSlope as WedgeSlope_ } from './build/shapes';
import type { StationSet as CoreStationSet } from './build/station-sets';
import type { DesignModuleSlot as CoreDesignModuleSlot } from './build/systems-edits';
import type { AddWindowOptions as CoreAddWindowOptions, WindowAt as CoreWindowAt, WindowIn as CoreWindowIn, WindscreenAt as CoreWindscreenAt } from './build/windows';
import type { CompressedSizeCheck as CoreCompressedSizeCheck, SizeRule as CoreSizeRule } from './checks/blueprint-v2';
import type { CombatValues as CoreCombatValues } from './checks/combat';
import type { CrewDoor as CoreCrewDoor, CrewJob as CoreCrewJob, CrewRoles as CoreCrewRoles, CrewRow as CoreCrewRow } from './checks/crew-roles';
import type { CheckDelta as CoreCheckDelta } from './checks/delta';
import type { DoorInfo as CoreDoorInfo } from './checks/diagnostics-door-motion';
import type {
  RouteExplanation as CoreRouteExplanation, RouteFailure as CoreRouteFailure, RouteLeg as CoreRouteLeg, RouteLegKind as CoreRouteLegKind,
} from './checks/diagnostics-pathing';
import type { ModuleInfo as CoreModuleInfo, ModuleSlot as CoreModuleSlot } from './checks/modules';
import type { CheckResult as CoreCheckResult, Problem as CoreProblem, IgnoredCause as CoreIgnoredCause, ProblemCause as CoreProblemCause, ProblemCauses as CoreProblemCauses } from './checks/problem';
import type { Box as CoreBox, ShipReport as CoreShipReport } from './checks/report';
import type { ReportLine as CoreReportLine, ReportSection as CoreReportSection } from './checks/report-text';
import type { Allocation as CoreAllocation, Rebalanced as CoreRebalanced, VolumeKey as CoreVolumeKey } from './checks/volumes';
import type { DoorRecord as CoreDoorRecord } from './companion/doors';
import type {
  Companion as CoreCompanion, CompanionOp as CoreCompanionOp, LiveSymmetry as CoreLiveSymmetry, ProbeEnd as CoreProbeEnd, RecoveryLeftOut as CoreRecoveryLeftOut,
  ReferencePlane as CoreReferencePlane, SavedProbe as CoreSavedProbe, StaleEntry as CoreStaleEntry, StationSetChange as CoreStationSetChange,
} from './companion/index';
import type { LinkGroup as CoreLinkGroup } from './companion/links';
import type { NewPartType as CoreNewPartType } from './companion/new-part-type';
import type {
  CachedDoorRecord as CoreCachedDoorRecord, CachedProp as CoreCachedProp, LibraryRef as CoreLibraryRef, PlacedPart as CorePlacedPart, PlacedProp as CorePlacedProp,
  PlacedProps as CorePlacedProps,
} from './companion/placed-props';
import type { PropDef as CorePropDef, PropLibrary as CorePropLibrary } from './companion/prop-library';
import type {
  Corner as Corner_, FitOptions as FitOptions_, Gap as Gap_, GapReason as GapReason_, GravityArea as GravityArea_, GravityDown as GravityDown_, Leg as Leg_,
  LightArea as LightArea_, LinkEnd as LinkEnd_, Piece as Piece_, Run as Run_, RunSection as RunSection_, RunShape as RunShape_, Space as Space_,
  OwnedJob as OwnedJob_, OwnedPart as OwnedPart_, RoomLink as RoomLink_,
  RoomRecord as RoomRecord_, RoomsEntry as RoomsEntry_,
} from './companion/rooms';
import type { Sketch as CoreSketch } from './companion/sketches';
import type { SurfaceEntry as CoreSurfaceEntry, SurfaceTexture as CoreSurfaceTexture, TextureSource as CoreTextureSource } from './companion/surface';
import type { PaintLayer as CorePaintLayer, PaintStack as CorePaintStack, Raster as CoreRaster } from './companion/surface-paint';
import type { PendingSeam as CorePendingSeam, UvLayer as CoreUvLayer, UvPin as CoreUvPin } from './companion/surface-uv';
import type { SystemsEntry as CoreSystemsEntry } from './companion/systems';
import type { ExportedFaces as CoreExportedFaces, ExportOptions as CoreExportOptions } from './export/mesh';
import type { FitView as CoreFitView, ReferenceFit as CoreReferenceFit, ReferenceViewFit as CoreReferenceViewFit } from './fit/reference';
import type { QColor } from './format/binary';
import type { Design as CoreDesign, PaletteSlot as CorePaletteSlot } from './format/design';
import type { DesignFields as CoreDesignFields } from './format/design-fields';
import type { Face as CoreFace, FaceAttr } from './format/geometry';
import type { Part as CorePart, PartFamily as CorePartFamily, PartKind as CorePartKind } from './format/parts';
import type { LeafFrame as CoreLeafFrame } from './geometry/leaf-frame';
import type { LiftStop as LiftStop_, PathGraph as PathGraph_ } from './geometry/paths';
import type { DesignState as CoreDesignState, StoredStates as CoreStoredStates } from './geometry/state';
import type { VoidKind as CoreVoidKind } from './geometry/voids';
import type { HullVolumeParts as CoreHullVolumeParts } from './geometry/volume';
import type { CheckClientBase } from './host/check-client';
import type { CheckHostBase, CheckHostOptions } from './host/check-host';
import type { CheckServerBase, CheckServerOptions } from './host/check-server';
import type { ImportOptions as CoreImportOptions, ImportReport as CoreImportReport, MeshFormat as CoreMeshFormat } from './import/index';
import type { GuideSource as CoreGuideSource, GuideStep as CoreGuideStep } from './knowledge/guide';
import type { PartReference as CorePartReference } from './knowledge/parts';
import type { LookName as CoreLookName } from './knowledge/textures';
import type { DoorOptions as CoreDoorOptions } from './model/build';
import type { FaceRef as FaceRef_, OperatorPlace as CoreOperatorPlace, setDesignProperties as setDesignProperties_ } from './model/commands';
import type {
  ChangeEvent as CoreChangeEvent, Command, DesignDocument as CoreDesignDocument, DesignDocumentOptions, NoteWarning as CoreNoteWarning,
} from './model/document';
import type { Mat4 as Mat4_ } from './model/mat4';
import type { DesignPatch as CoreDesignPatch } from './model/patch';
import type { SettingSpec as CoreSettingSpec, SettingValue as CoreSettingValue } from './model/settings';
import type { TurretPiece as CoreTurretPiece } from './model/transform';
import type { CustomView as CoreCustomView, ViewName as CoreViewName } from './render/cameras';
import type { EffectClock, EffectState } from './render/effect-clock';
import type { IconParts } from './render/icon-parts';
import type { RenderOptions as CoreRenderOptions } from './render/index';
import type { SightOptions as CoreSightOptions, SightReport as CoreSightReport, ViewCone as CoreViewCone, ViewConeOptions as CoreViewConeOptions } from './render/sight';
import type { ThemeColors as CoreThemeColors } from './render/theme';
import type { AtlasOptions as CoreAtlasOptions, AtlasPlan as CoreAtlasPlan } from './texture/atlas-sheet';
import type { AutoDensity as CoreAutoDensity, DensityRole as CoreDensityRole } from './texture/auto-density';
import type { FaceFigures as CoreFaceFigures, FaceTexture as CoreFaceTexture } from './texture/face-figures';
import type { ProjectMode as CoreProjectMode } from './texture/game-projections';
import type { Island as CoreIsland, UvCornerRef as CoreUvCornerRef } from './texture/islands';
import type { PackOptions as CorePackOptions, PackPlan as CorePackPlan } from './texture/pack';
import type { IslandPackReport as CoreIslandPackReport, PackIslandsOptions as CorePackIslandsOptions } from './texture/pack-islands';
import type { LayerBytes as CoreLayerBytes, LayerTrouble as CoreLayerTrouble } from './texture/paint/files';
import type { LaidLayer as CoreLaidLayer, TileDrawer as CoreTileDrawer } from './texture/paint/flatten';
import type { PixelDelta as CorePixelDelta } from './texture/paint/raster';
import type { LayerPatch as CoreLayerPatch, addLayer as coreAddLayer } from './texture/paint/stack';
import type { SlotRow as CoreSlotRow } from './texture/palette';
import type { PlannedSlot as CorePlannedSlot, TextureRequest as CoreTextureRequest } from './texture/planner';
import type { ImageCompressor as CoreImageCompressor, ImagePreview as CoreImagePreview } from './texture/preview';
import type { HandProjection as CoreHandProjection } from './texture/project-hand';
import type { UvReport as CoreUvReport } from './texture/report';
import type { ScreenLayoutName as CoreScreenLayoutName } from './texture/screens/layouts';
import type { PaletteReport as CorePaletteReport } from './texture/slots';
import type { RoomOffer as CoreRoomOffer, RoomOffers as CoreRoomOffers } from './texture/room-offers';
import type { StripSpec as CoreStripSpec } from './texture/strip-uv';
import type {
  AddTextureOptions as CoreAddTextureOptions, AddTextureSource as CoreAddTextureSource, ApplySource as CoreApplySource, ApplyTextureOptions as CoreApplyTextureOptions,
} from './texture/textures';
import type { UnwrapMethod as CoreUnwrapMethod, UnwrapOptions as CoreUnwrapOptions } from './texture/unwrap';
import type { UvSelection as CoreUvSelection } from './texture/uv';
import type { UvEdge as CoreUvEdge, UvTransform as CoreUvTransform } from './texture/uv-edits';
// The one class of it is document.ts's: a host's `document` is that very type.
export type { DesignDocument } from '../document';
export type { FontOption } from './api/option-bags';
export type { Suggestion } from './format/errors';
export type { CheckHostOptions } from './host/check-host';
export type { CheckServerOptions } from './host/check-server';
export type { CheckAnswer, CheckJob, HostEvent, HeldPaint, HostRequest, LayerToSave, OutsideHow, OutsideResult, PortLike, SheetNotes } from './host/protocol';
export type { EffectClock, EffectState } from './render/effect-clock';
export type { FaceColour } from './render/face-colours';
export type { Alert, DoorButtons, EngineStreaks, GameMesh, GameModels, GamePicture, GamePixels, GameScreens, ModelKind, PlacedModel, ShieldBubble, ShipState, ShownEffect } from './render/game';
export type { Beacon, LampSprite, LightSprite, ShipLamp, ShipLamps, ShipLight, ShipLook, ShipPicture } from './render/look';
export type { IconParts } from './render/icon-parts';
export type { LibraryTextureRule } from './render/library';
export type { OwnPicture, OwnTextureImage } from './render/own-image';
export type { LibraryTextureImage, SlotSource } from './render/sampler';
export type { Fade, FacesWhere, FinishPatch, Rgb, SystemName, TieOptions } from './texture/finish';

/** `T` with every property and array readonly, all the way down (bytes stay Uint8Array: treat them as read-only). */
export type DeepReadonly<T> = T extends Uint8Array ? T : T extends (...args: never[]) => unknown ? T : T extends object ? {
    readonly [K in keyof T]: DeepReadonly<T[K]>;
} : T;

/** A point or direction [x, y, z] in feet, z up. */
export type Vec3 = readonly [number, number, number];

/** A 2D point [x, y] in feet (a footprint or profile corner). */
export type Vec2 = Vec2_;

/** The side of a wedge at full height (wedge, shapeFaces): 'x+' at max x, 'x-' at min x, 'y+', 'y-'. */
export type WedgeSlope = WedgeSlope_;

/** A 4×4 affine matrix as 16 numbers, row by row; its bottom row is 0, 0, 0, 1. */
export type Mat4 = Mat4_;

/** A design: its header fields, its parts and the raw bytes kept for a byte-exact save. */
export type Design = DeepReadonly<CoreDesign>;

/** What changed between two designs: the fields other than the parts that differ, whole, and the part list after the change with each part kept as it was named by its index in the old list. Empty when they are the same object. Plain data: it crosses a worker port. */
export type DesignPatch = DeepReadonly<CoreDesignPatch>;

/** One part: its id, type, header, faces and the raw bytes of its type-specific fields. */
export type Part = DeepReadonly<CorePart>;

/** One face: its type (1 tri, 2 quad, 3 polygon), raw attributes and triangles of three vertices each. */
export type Face = DeepReadonly<CoreFace>;

/** A colour as the file stores it (a QColor: spec, alpha, red, green, blue, pad, each a 16-bit value but spec). */
export type Colour = DeepReadonly<QColor>;

/** A palette slot: a texture library id, or a custom PNG image with its name. */
export type PaletteSlot = DeepReadonly<CorePaletteSlot>;

/** The state doors and landing gear are in, and whether crew can unlock doors. */
export type DesignState = DeepReadonly<CoreDesignState>;

/**
 * What an edit changed: the part ids added, removed and changed. A change of kind 'design' also touched the design's
 * header (its name, properties or palette); the core's edits give its part ids too, and a host's own command may not.
 */
export type ChangeEvent = DeepReadonly<CoreChangeEvent>;

/** One of a change's notes that warns, with its short form for a status bar (its `warnings`). */
export type NoteWarning = DeepReadonly<CoreNoteWarning>;

/** A setting's value: a number, true or false, text, or [x, y, z] (a point, or a colour in 0..1). */
export type SettingValue = DeepReadonly<CoreSettingValue>;

/** One setting a part has: its name, kind, choices and range. */
export type SettingSpec = DeepReadonly<CoreSettingSpec>;

/** One problem a check found: id, severity, whether it blocks Finalize, text, parts and points, and its repair. */
export type Problem = DeepReadonly<CoreProblem>;
/** One line of what is wrong with a ship, for all the problems of one cause (problemCauses). */
export type ProblemCause = DeepReadonly<CoreProblemCause>;
/** What the user ignores of a ship's problems (problemCauses). */
export type IgnoredCause = DeepReadonly<CoreIgnoredCause>;
/** The causes of a ship's problems, those the user ignores, and what is fine about it. */
export type ProblemCauses = DeepReadonly<CoreProblemCauses>;

/** What a later check added and resolved compared with an earlier one: { added, resolved, unchanged }. */
export type CheckDelta = DeepReadonly<CoreCheckDelta>;

/** checkDesign's report: the problems, the ship report and calculated values, and what could not be checked. */
export type CheckResult = DeepReadonly<CoreCheckResult>;

/** fitReport's answer: each room against the hull, whether the interior fits, and the scale that would fix it. */
export type FitReport = DeepReadonly<CoreFitReport>;

/** What a part type is for, how it is placed, its states and settings with their defaults. */
export type PartReference = DeepReadonly<CorePartReference>;

export type GuideStep = CoreGuideStep;

export type GuideSource = CoreGuideSource;

/** A named orthographic view. */
export type ViewName = CoreViewName;

/**
 * A camera of your own: where the eye is, what it looks at, and optionally which way is up. Perspective, with fovDeg
 * the vertical field of view (1 to 170, default 70; the picture is square, so it is the horizontal one too); or
 * orthographic when it gives orthoHeight, the feet seen from the picture's bottom edge to its top, centred on the
 * target and looking along eye to target (fovDeg is then ignored). A lens out of range is refused, naming the field.
 */
export type CustomView = DeepReadonly<CoreCustomView>;

/** How to render: view (a named view, or a CustomView with its lens), size, cutaway, overlays, highlighted parts, labels, state, the problems to mark, and which of the game's drawings to show (look), with the empire's colours, name and flag. */
export type RenderOptions = DeepReadonly<CoreRenderOptions>;

/** What a void is: a room void, a hull void or an environment void. */
export type VoidKind = CoreVoidKind;

/** A part's geometry for newPart: { faces }, a quad { at, facing, size?, up? }, or a segment { from, to, facing? }. */
export type PartGeometry = DeepReadonly<CorePartGeometry>;

/**
 * A part's faces given as shapes, for the addPartOfType edit: { faces: { shapes: [{ shape, args }, ...] } }, each shape
 * one of the shape builders by name with its arguments. Plain data, so an edit holding it survives JSON, where faces
 * themselves (which hold bytes) don't.
 */
export interface FacesAsShapes {
    readonly faces: {
        readonly shapes: readonly {
            readonly shape: string;
            readonly args: readonly unknown[];
        }[];
    };
}

/** What newPart takes besides geometry and settings: { group?, operator? }, operator a station's { distance?, height?, at?, facing? }. */
export type NewPartOptions = DeepReadonly<CoreNewPartOptions>;

/** The options of a new door: group, switch locations, access, lift stop and door bits. */
export type DoorOptions = DeepReadonly<CoreDoorOptions>;

/** Where a door between rooms goes: a point on the shared wall, and optionally its width and height in feet. */
export type DoorAt = DeepReadonly<CoreDoorAt>;

/** What addDoorBetween takes besides the place: { hull?, texIndex? }. */
export type DoorBetweenOptions = DeepReadonly<CoreDoorBetweenOptions>;

/** How a door moves from Closed to Open: a slide, a swing or a split, as makeDoor takes it (build/door-motion.ts). */
export type DoorMotion = DeepReadonly<CoreDoorMotion>;

/** One side of a door: a Room part or room void id, or 'outside' for a hull door's outer side. */
export type DoorSide = CoreDoorSide;

/** What makeDoor takes: { motion?, preset?, access?, sides?, helpers?, states? }. */
export type MakeDoorOptions = DeepReadonly<CoreMakeDoorOptions>;

/** What the door builder remembers about a door it made, kept in the companion: motion, preset, sides and the helper parts it added. */
export type DoorRecord = DeepReadonly<CoreDoorRecord>;

/** doorDefaults' answer: the motion, preset, access and sides makeDoor would use for the parts, the leaf's frame and the notes it would give. */
export type DoorDefaults = DeepReadonly<CoreDoorDefaults>;

/** A leaf's frame: its center, the way it faces (n), along it (t) and up, and its width, height and thickness (leafFrame). */
export type LeafFrame = DeepReadonly<CoreLeafFrame>;

/** doorInfo's answer: a door's stored states, its stored state and access, its switches as stored and where the game puts them, its collision box, and its tied voids and paths. */
export type DoorInfo = DeepReadonly<CoreDoorInfo>;

/** A boarding ramp for addBoardingRamp and addRampPath: its way out, walking surface, voids' tops, crew path and switches (build/ramp.ts). */
export type BoardingRampSpec = DeepReadonly<CoreBoardingRampSpec>;

export type WindowIn = DeepReadonly<CoreWindowIn>;

export type WindowAt = DeepReadonly<CoreWindowAt>;

export type WindscreenAt = DeepReadonly<CoreWindscreenAt>;

export type AddWindowOptions = DeepReadonly<CoreAddWindowOptions>;

export type SightOptions = DeepReadonly<CoreSightOptions>;

export type ViewConeOptions = DeepReadonly<CoreViewConeOptions>;

export type ViewCone = DeepReadonly<CoreViewCone>;

export type SightReport = DeepReadonly<CoreSightReport>;

/** A room's options: its group name, light ('Bright', 'Dim', 'Dark'), sunlit, walls ('none') and its void's gravity. */
export type RoomOptions = DeepReadonly<CoreRoomOptions>;

/** A sloped ceiling: the plane z + slopeX·x + slopeY·y, in feet. */
export interface CeilingPlane {
    readonly z: number;
    readonly slopeX: number;
    readonly slopeY: number;
}

/** A room: a box [min, max], or a footprint polygon with its floor height and a flat or sloped ceiling. */
export type RoomSpec = {
    readonly box: readonly [Vec3, Vec3];
} | {
    readonly footprint: readonly Vec2[];
    readonly floor: number;
    readonly ceiling: number | CeilingPlane;
};

/** A lift stop for addLift and setLiftStops: its name and either the offset of the car and room void at the stop, in feet, or its whole matrix (16 numbers, as liftBody gives them). */
export type LiftStopSpec = DeepReadonly<CoreLiftStopSpec>;

/**
 * A lift for addLift: its car and its room void in the lift's own frame (where they stand at offset (0, 0, 0)), each
 * as faces or as shapes ({ shapes: [{ shape, args }] }), and its stops.
 */
export interface LiftSpec {
    readonly car: readonly Face[] | {
        readonly shapes: readonly {
            readonly shape: string;
            readonly args: readonly unknown[];
        }[];
    };
    readonly roomVoid: readonly Face[] | {
        readonly shapes: readonly {
            readonly shape: string;
            readonly args: readonly unknown[];
        }[];
    };
    readonly stops: readonly LiftStopSpec[];
}

/** A face named by its part, its state (for a door, landing gear, lift or turret) and its index in that state's mesh. */
export type FaceRef = DeepReadonly<FaceRef_>;

/**
 * Faces for the UV tools: part `part`'s, all or those listed by index (`state` picks one state's mesh of a door, gear,
 * lift or turret; every state by default). A whole part skips flat-colour (zero-UV), overlay and effect faces unless
 * `include` is 'all'.
 */
export type UvSelection = DeepReadonly<CoreUvSelection>;

/**
 * uvReport's findings: faces measured and skipped, pixels per foot and how far that drifts, stretch (mean and worst),
 * mirrored triangles, where the texture breaks (how many edges, what share of their length, and how many on gentle
 * bends), faces stretched past 3, seams, mismatched edges, UVs out of range, slot 1 use, and what they leave out (notes).
 */
export type UvReport = DeepReadonly<CoreUvReport>;

/** A face attribute change for setFaceAttributes: each named attribute set to a value, or null to clear it. */
export type FaceAttributesPatch = DeepReadonly<Partial<Record<keyof FaceAttr, number | QColor | null>>>;

/** A face's attributes, decoded from its attribute bytes: those it stores, the rest left out (faceAttributes). */
export type FaceAttributes = DeepReadonly<FaceAttr>;

/** An empire's theme colours, each [r, g, b] from 0 to 255; those left out are the game designer's (facePaint). */
export type ThemeColors = DeepReadonly<CoreThemeColors>;

/** The base a part type's class derives from in the game (partFamily). */
export type PartFamily = CorePartFamily;

/** Where a part keeps its geometry: 'list', 'quad', 'state', or 'path' (partKindOf). */
export type PartKind = CorePartKind;

/** Options for changePartType. */
export interface ChangePartTypeOptions {
    readonly quadMode?: 'fit' | 'addFront';
    readonly state?: number;
}

/** Options for extractFaceToPart. */
export interface ExtractFaceToPartOptions {
    readonly state?: number;
}

/**
 * The walk-path network in a state, in pieces (pathNetwork): each piece's id, its pathGraph nodes and segments, the
 * parts its segments come from and its hull exits (nodes of walk or ladder paths outside the hull). `pieceOf` gives each
 * node's piece (-1 for a node with no usable segment), and `main` is the main piece's id (-1 when there are no pieces).
 */
export interface PathNetwork {
    readonly pieces: readonly {
        readonly id: number;
        readonly nodes: readonly number[];
        readonly segments: readonly number[];
        readonly parts: readonly number[];
        readonly exits: readonly number[];
    }[];
    readonly pieceOf: readonly number[];
    readonly main: number;
}

/** A named face look: 'light strip', 'animated sign', 'flat colour' or 'glass'. */
export type LookName = CoreLookName;

/** What setDesignProperties changes: the name, the description, the structure, the streamlining and the design's properties. */
export type DesignPropertiesPatch = DeepReadonly<Parameters<typeof setDesignProperties_>[0]>;

/** What designProperties reads: the name, the description as text, the structure and the streamlining. */
export type DesignFields = DeepReadonly<CoreDesignFields>;

/** How an NPC gets between two points: whether it can, and the points it walks through. */
export interface Route {
    readonly ok: boolean;
    readonly points: readonly Vec3[];
}

/** Where a straight move is first blocked, and the part that blocks it. */
export interface PathBlock {
    readonly at: Vec3;
    readonly partId: number;
}

/**
 * How a leg of a route was walked (explainRoute): 'direct' (the straight line to the target, nothing in the way),
 * 'to-network' (straight to the network's first node, or from outside to a hull exit), 'walk', 'ladder' or 'lift' (along
 * a path or lift segment of the network), 'around-hull' (a step round the hull outside) or 'from-network' (off the
 * network to the target).
 */
export type RouteLegKind = CoreRouteLegKind;

/** One leg of a route: its ends, how it was walked, the path or lift part (null off the network), its length and its rise in z, in feet. */
export type RouteLeg = DeepReadonly<CoreRouteLeg>;

/** Why a route fails (explainRoute), with the facts in `text`; a blocker is given by part id, as pathBlocker gives it. */
export type RouteFailure = {
    readonly reason: 'no-path-end-in-sight';
    readonly end: 'from' | 'to';
    readonly tried: readonly {
        readonly node: number;
        readonly at: Vec3;
        readonly blockedBy: PathBlock | null;
    }[];
    readonly text: string;
} | DeepReadonly<Exclude<CoreRouteFailure, {
    reason: 'no-path-end-in-sight';
}>>;

/** A route with its legs, and why it fails when it does (explainRoute). */
export type RouteExplanation = DeepReadonly<Omit<CoreRouteExplanation, 'failure'>> & {
    readonly failure: RouteFailure | null;
};

/** What a crew spot is (crewSpots): a station's 'operator', a 'console' user, a turret's 'gunner', a 'berth', a 'post', or a medic's 'patient'. */
export type CrewSpotKind = CoreCrewSpotKind;

/** Where one of a part's crew is and the way they face (crewSpots). */
export type CrewSpot = DeepReadonly<CoreCrewSpot>;

/** Where setOperatorPlace puts a station's operator or a turret's gunner: a place, a direction to face or 'screen', or both. */
export type OperatorPlace = DeepReadonly<CoreOperatorPlace>;

/** The companion file's data: station-set overrides and saved probes kept next to a design (readCompanion). */
export type Companion = DeepReadonly<CoreCompanion>;

/** A prop of a prop library: its name, its frame (prop coordinates to library coordinates), its members by stable id ('m<n>') to part id. */
export type PropDef = DeepReadonly<CorePropDef>;

/** A prop library's key: its id, the counter its prop keys and stable ids come from (never going down), and its props by key ('prop-<n>'). */
export type PropLibrary = DeepReadonly<CorePropLibrary>;

/** What a part does in a prop: shape (Hull), roomDecor (Mesh), door, doorHelper (a door's doorway void, hull void or walk path). */
export type PropRole = CorePropRole;

/** A part type a prop may hold: its role, and whether a placed copy keeps its library group ('keep') or takes the room's ('room'). */
export type PropPartType = DeepReadonly<CorePropPartType>;

/** A placed part: its id, the library member (stable id) it came from, and its placement (prop frame to here). */
export type PlacedPart = DeepReadonly<CorePlacedPart>;

/** A placed prop: its library ref and prop key, where its frame went, its room groups, its parts, the members deleted here, and its slot map. */
export type PlacedProp = DeepReadonly<CorePlacedProp>;

/** A door record as a cached prop keeps it: its helpers by stable id, sides null. */
export type CachedDoorRecord = DeepReadonly<CoreCachedDoorRecord>;

/** A prop as last read: its name, its members in its frame (stable id to base64 of a one-part design), its door records by stable id, and the contents of the palette slots its members use. */
export type CachedProp = DeepReadonly<CoreCachedProp>;

/** A library a design places from: its relative path, its id, and each prop as last read. */
export type LibraryRef = DeepReadonly<CoreLibraryRef>;

/** A design's placed props: library refs by key ('lib-1', ...) and placed props by key ('placed-1', ...). */
export type PlacedProps = DeepReadonly<CorePlacedProps>;

/** A placed part's overrides (propOverrides): whether its shape, its paint, or both, differ from its library part's. */
export type PartOverride = DeepReadonly<CorePartOverride>;

/** A placed prop's standing against its library (propStatus): current, outOfDate, missing, otherLibrary or notInLibrary. */
export type PropStatus = CorePropStatus;

/** A placed prop by key ({ placed: 'placed-1' }) or one placed part by id ({ part: 12 }): what revertPropOverrides and makePropLocal take. */
export type PropTarget = DeepReadonly<CorePropTarget>;

/** One end of a saved probe: a part or a point. */
export type ProbeEnd = DeepReadonly<CoreProbeEnd>;

/** A probe kept by name in the companion file. */
export type SavedProbe = DeepReadonly<CoreSavedProbe>;

/** A companion entry that names a part the design no longer holds, or a hidden face that matches none of its part's faces anymore (staleEntries). */
export type StaleEntry = DeepReadonly<CoreStaleEntry>;

/** A station or console and the parts that make its terminal with it, by id, with the companion's adds and removes (stationSets). */
export type StationSet = DeepReadonly<CoreStationSet>;

/** The edits a companion takes: setStationSet, saveProbe, deleteProbe, dropStaleEntries, setReference, setReferences, removeReference, setLiveSymmetry, unlinkPart, setSketch, setSketches, removeSketch, setPartName, hideFaces, showFaces, makeProp, updateProp, dissolveProp, makePropLocal, relocateLibrary, setQuality, setNewPartType, setGuideStep, setIgnored, putBackNotes. */
export type CompanionOp = CoreCompanionOp;

/**
 * A reference picture kept in the companion: its id ('ref-1', ...), its file relative to the design's folder, the axis
 * view it was put on (or null), its centre, right (u) and up (v), its size in feet (height kept to the picture's
 * aspect), opacity 0 to 1, and whether it is locked and shown.
 */
export type ReferencePlane = DeepReadonly<CoreReferencePlane>;

/** A part kept symmetric while it is edited: the plane square to `axis` at `at` feet, the side `keep` kept. */
export type LiveSymmetry = DeepReadonly<CoreLiveSymmetry>;

/**
 * Strokes drawn over a reference picture or in the view, as Blender's annotation layers: its id ('sketch-1', ...), `on`
 * a picture ({ reference: 'ref-1' }, its strokes [right, up] feet from the picture's center, in its own frame) or
 * 'world' (strokes [x, y, z] in feet), each stroke two or more points, and whether it is hidden and locked.
 */
export type Sketch = DeepReadonly<CoreSketch>;

/** A companion edit as data: the edit's name and its arguments. Turn it into an undo step with commandOfCompanionEdit. */
export interface CompanionEdit {
    readonly op: CompanionOp;
    readonly args: readonly unknown[];
}

/** A station set's change (setStationSet): the part ids to add to the set and to take out of it. A list left out is empty. */
export type StationSetChange = DeepReadonly<CoreStationSetChange>;

/** A design's walk-path network: its nodes and segments. */
export type PathGraph = DeepReadonly<PathGraph_>;

/** A lift stop and whether the game links it at Finalize. */
export type LiftStop = DeepReadonly<LiftStop_>;

/** A model file's format, for importMesh and previewImport: 'obj', 'stl' (ASCII or binary), 'gltf' (embedded buffers) or 'glb'. */
export type MeshFormat = CoreMeshFormat;

/** How importMesh and previewImport read a model file (see importMesh). */
export type ImportOptions = DeepReadonly<CoreImportOptions>;

/** How exportMesh writes a model file (see exportMesh). */
export type ExportOptions = DeepReadonly<CoreExportOptions>;

/** How an export's faces go into an OBJ (see exportFaces). */
export type ExportedFaces = DeepReadonly<CoreExportedFaces>;

/** What an import makes and costs (see previewImport). */
export type ImportReport = DeepReadonly<CoreImportReport>;

/** A prop library as read (placeProps, propsIn, doorPropRooms): its design, its companion and its path from this design's folder. */
export type LibraryInput = DeepReadonly<CoreLibraryInput>;

/** One placement of a prop (placeProps): its key, the matrix from its frame, its room group, and a door prop's back room group. */
export type PropPlacement = DeepReadonly<CorePropPlacement>;

/** A library's prop as listed for placing (propsIn): key, name, member part ids, its box in its own frame, why it can't be placed. */
export type PropListing = DeepReadonly<CorePropListing>;

/** One piece of a kit library (kitPieces): its group name, its parts' ids and the box round its faces. */
export type KitPiece = DeepReadonly<CoreKitPiece>;

/** One copy of a kit piece (placeKit): the piece's name, the matrix that moves it, the group its parts go in. */
export type KitPlacement = DeepReadonly<CoreKitPlacement>;

/** The name of an edit: one of EDIT_OPS. */
export type EditOp = keyof typeof EDITS;

/** An edit as data: the edit's name and its arguments. Run it with applyEdit, or turn it into a Command with commandOf. */
export interface Edit {
    readonly op: EditOp;
    readonly args: readonly unknown[];
}

/** A design after an edit, and what the edit changed. */
export interface EditResult {
    readonly design: Design;
    readonly change: ChangeEvent;
}

/**
 * Reads a .SoH file's bytes into a design. Throws SohError when the bytes are not a design this library can read,
 * and for a building design: this tool doesn't support buildings yet (they come after v1).
 */
export declare function loadDesign(bytes: Uint8Array): Design;

/**
 * patchDesign(before, patch): the design `patch` (from diffDesign(before, after)) turns `before` into. `before` itself
 * for an empty patch; the parts the patch keeps are `before`'s own objects. A patch that names a part index `before`
 * lacks is for another design: a SohError. The new design must not be mutated (see the file header).
 */
export declare function patchDesign(before: Design, patch: DesignPatch): Design;

/** How an edit's argument is checked before its command is made. */
export type ArgKind = 'part' | 'id' | 'ids' | 'matrix' | 'faces' | 'object' | 'whole' | 'number' | 'text' | 'typeName' | 'faceIndices' | 'any';

/** One argument of an edit: its name, how it is checked, and whether it may be left out. */
export interface Param {
    readonly name: string;
    readonly kind: ArgKind;
    readonly optional?: true;
}

/** Each edit's arguments and core command, by name. */
export declare const EDITS: {
    readonly addPart: {
        readonly params: readonly [Param];
        readonly make: (part: unknown) => Command;
    };
    readonly deletePart: {
        readonly params: readonly [Param];
        readonly make: (id: unknown) => Command;
    };
    readonly duplicatePart: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, m?: unknown) => Command;
    };
    readonly duplicateLinked: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, m?: unknown) => Command;
    };
    readonly transformParts: {
        readonly params: readonly [Param, Param];
        readonly make: (ids: unknown, m: unknown) => Command;
    };
    readonly transformDesign: {
        readonly params: readonly [Param];
        readonly make: (m: unknown) => Command;
    };
    readonly moveTurretPiece: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, piece: unknown, m: unknown) => Command;
    };
    readonly setPartSettings: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, values: unknown) => Command;
    };
    readonly setPartState: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, state: unknown) => Command;
    };
    readonly setPartFlags: {
        readonly params: readonly [Param, Param];
        readonly make: (ids: unknown, flags: unknown) => Command;
    };
    readonly setPathEnds: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, ends: unknown) => Command;
    };
    readonly setOperatorPlace: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, place: unknown) => Command;
    };
    readonly setFaceAttributes: {
        readonly params: readonly [Param, Param, Param, Param];
        readonly make: (id: unknown, faces: unknown, patch: unknown, opts?: unknown) => Command;
    };
    readonly replaceGeometry: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, faces: unknown, opts?: unknown) => Command;
    };
    readonly smoothParts: {
        readonly params: readonly [Param, Param];
        readonly make: (ids: unknown, opts?: unknown) => Command;
    };
    readonly flattenParts: {
        readonly params: readonly [Param, Param];
        readonly make: (ids: unknown, opts?: unknown) => Command;
    };
    readonly projectPartUV: {
        readonly params: readonly [Param, Param, Param, Param];
        readonly make: (ids: unknown, mode: unknown, grid: unknown, opts?: unknown) => Command;
    };
    readonly importMesh: {
        readonly params: readonly [Param, Param];
        readonly make: (data: unknown, opts: unknown) => Command;
    };
    readonly setDesignProperties: {
        readonly params: readonly [Param];
        readonly make: (patch: unknown) => Command;
    };
    readonly setPaletteSlot: {
        readonly params: readonly [Param, Param];
        readonly make: (index: unknown, slot: unknown) => Command;
    };
    readonly addTexture: {
        readonly params: readonly [Param, Param];
        readonly make: (source: unknown, opts?: unknown) => Command;
    };
    readonly renameTexture: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, name: unknown) => Command;
    };
    readonly setTextureKind: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, repeats: unknown) => Command;
    };
    readonly applyTexture: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (faces: unknown, texture: unknown, opts?: unknown) => Command;
    };
    readonly packPalette: {
        readonly params: readonly [Param];
        readonly make: (opts?: unknown) => Command;
    };
    readonly clearSlots: {
        readonly params: readonly [Param];
        readonly make: (offers: unknown) => Command;
    };
    readonly moveSlot: {
        readonly params: readonly [Param, Param];
        readonly make: (from: unknown, to: unknown) => Command;
    };
    readonly mergeSlots: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (from: unknown, into: unknown, opts?: unknown) => Command;
    };
    readonly freeSlot: {
        readonly params: readonly [Param, Param];
        readonly make: (slot: unknown, opts?: unknown) => Command;
    };
    readonly pinSlot: {
        readonly params: readonly [Param, Param];
        readonly make: (slot: unknown, on: unknown) => Command;
    };
    readonly replaceTextureImage: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (target: unknown, png: unknown, opts?: unknown) => Command;
    };
    readonly startStack: {
        readonly params: readonly [Param, Param];
        readonly make: (texture: unknown, opts?: unknown) => Command;
    };
    readonly addLayer: {
        readonly params: readonly [Param, Param];
        readonly make: (texture: unknown, layer: unknown) => Command;
    };
    readonly setLayer: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (texture: unknown, layer: unknown, patch: unknown) => Command;
    };
    readonly removeLayer: {
        readonly params: readonly [Param, Param];
        readonly make: (texture: unknown, layer: unknown) => Command;
    };
    readonly moveLayer: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (texture: unknown, layer: unknown, to: unknown) => Command;
    };
    readonly resizeStack: {
        readonly params: readonly [Param, Param];
        readonly make: (texture: unknown, size: unknown) => Command;
    };
    readonly setLayerImage: {
        readonly params: readonly [Param, Param, Param, Param];
        readonly make: (texture: unknown, layer: unknown, png: unknown, opts?: unknown) => Command;
    };
    readonly commitTexture: {
        readonly params: readonly [Param, Param];
        readonly make: (texture: unknown, opts?: unknown) => Command;
    };
    readonly commitTextures: {
        readonly params: readonly [];
        readonly make: () => Command;
    };
    readonly unwrap: {
        readonly params: readonly [Param, Param];
        readonly make: (faces: unknown, opts?: unknown) => Command;
    };
    readonly markSeams: {
        readonly params: readonly [Param, Param];
        readonly make: (target: unknown, on: unknown) => Command;
    };
    readonly seamsFromAngle: {
        readonly params: readonly [Param, Param];
        readonly make: (faces: unknown, deg?: unknown) => Command;
    };
    readonly clearPendingSeams: {
        readonly params: readonly [Param];
        readonly make: (faces: unknown) => Command;
    };
    readonly pinUVs: {
        readonly params: readonly [Param, Param, Param, Param];
        readonly make: (target: unknown, on: unknown, layer?: unknown, opts?: unknown) => Command;
    };
    readonly packIslands: {
        readonly params: readonly [Param, Param];
        readonly make: (target: unknown, opts?: unknown) => Command & {
            report(): readonly CoreIslandPackReport[];
        };
    };
    readonly stitchUVs: {
        readonly params: readonly [Param, Param];
        readonly make: (target: unknown, opts?: unknown) => Command;
    };
    readonly weldUVs: {
        readonly params: readonly [Param, Param];
        readonly make: (target: unknown, opts?: unknown) => Command;
    };
    readonly flipUVs: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (target: unknown, axis: unknown, opts?: unknown) => Command;
    };
    readonly alignUVs: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (target: unknown, axis: unknown, opts?: unknown) => Command;
    };
    readonly snapUVsToTexel: {
        readonly params: readonly [Param, Param];
        readonly make: (target: unknown, opts?: unknown) => Command;
    };
    readonly projectUV: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (faces: unknown, p: unknown, opts?: unknown) => Command;
    };
    readonly stripUV: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (faces: unknown, strip: unknown, opts?: unknown) => Command;
    };
    readonly setDetail: {
        readonly params: readonly [Param, Param];
        readonly make: (faces: unknown, weight: unknown) => Command;
    };
    readonly setOverlay: {
        readonly params: readonly [Param, Param];
        readonly make: (part: unknown, mode: unknown) => Command;
    };
    readonly setOwnTexels: {
        readonly params: readonly [Param, Param];
        readonly make: (faces: unknown, own: unknown) => Command;
    };
    readonly atlasTextures: {
        readonly params: readonly [Param, Param];
        readonly make: (target: unknown, opts?: unknown) => Command;
    };
    readonly makeDoorFromPart: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, opts?: unknown) => Command;
    };
    readonly makeDoor: {
        readonly params: readonly [Param, Param];
        readonly make: (ids: unknown, opts?: unknown) => Command;
    };
    readonly addDoor: {
        readonly params: readonly [Param, Param];
        readonly make: (faces: unknown, opts?: unknown) => Command;
    };
    readonly addLandingGear: {
        readonly params: readonly [Param, Param];
        readonly make: (faces: unknown, opts?: unknown) => Command;
    };
    readonly addPartOfType: {
        readonly params: readonly [Param, Param, Param, Param];
        readonly make: (type: unknown, geom: unknown, settings?: unknown, opts?: unknown) => Command;
    };
    readonly addScreenPlate: {
        readonly params: readonly [Param, Param];
        readonly make: (screen: unknown, opts: unknown) => Command;
    };
    readonly addRoom: {
        readonly params: readonly [Param, Param];
        readonly make: (spec: unknown, opts?: unknown) => Command;
    };
    readonly addBarrierBox: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (min: unknown, max: unknown, opts?: unknown) => Command;
    };
    readonly generateRoomVoid: {
        readonly params: readonly [Param];
        readonly make: (roomId: unknown) => Command;
    };
    readonly editRoom: {
        readonly params: readonly [Param, Param];
        readonly make: (roomId: unknown, spec: unknown) => Command;
    };
    readonly deleteRoom: {
        readonly params: readonly [Param];
        readonly make: (roomId: unknown) => Command;
    };
    readonly addLift: {
        readonly params: readonly [Param, Param];
        readonly make: (spec: unknown, opts?: unknown) => Command;
    };
    readonly setLiftStops: {
        readonly params: readonly [Param, Param];
        readonly make: (liftId: unknown, stops: unknown) => Command;
    };
    readonly addDoorBetween: {
        readonly params: readonly [Param, Param, Param, Param];
        readonly make: (roomA: unknown, roomB: unknown, at: unknown, opts?: unknown) => Command;
    };
    readonly addBoardingRamp: {
        readonly params: readonly [Param, Param];
        readonly make: (hatch: unknown, spec: unknown) => Command;
    };
    readonly addRampPath: {
        readonly params: readonly [Param, Param];
        readonly make: (hatch: unknown, spec: unknown) => Command;
    };
    readonly addWindow: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (where: unknown, at: unknown, opts?: unknown) => Command;
    };
    readonly addWindscreen: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (where: unknown, at: unknown, opts?: unknown) => Command;
    };
    readonly generateWalkPaths: {
        readonly params: readonly [Param];
        readonly make: (opts?: unknown) => Command;
    };
    readonly repair: {
        readonly params: readonly [Param, Param];
        readonly make: (repairId: unknown, problem: unknown) => Command;
    };
    readonly placeKit: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (library: unknown, placements: unknown, game?: unknown) => Command;
    };
    readonly placeProps: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (lib: unknown, placements: unknown, linked?: unknown) => Command;
    };
    readonly revertPropOverrides: {
        readonly params: readonly [Param];
        readonly make: (target: unknown) => Command;
    };
    readonly updateProps: {
        readonly params: readonly [Param, Param];
        readonly make: (libs: unknown, only?: unknown) => Command;
    };
    readonly duplicatePlacedProps: {
        readonly params: readonly [Param, Param];
        readonly make: (placed: unknown, m: unknown) => Command;
    };
    readonly pasteParts: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (clip: unknown, m: unknown, game?: unknown) => Command;
    };
    readonly scaleShip: {
        readonly params: readonly [Param];
        readonly make: (s: unknown) => Command;
    };
    readonly setVolumes: {
        readonly params: readonly [Param, Param];
        readonly make: (set: unknown, opts?: unknown) => Command;
    };
    readonly fitVolumes: {
        readonly params: readonly [];
        readonly make: () => Command;
    };
    readonly setModule: {
        readonly params: readonly [Param, Param];
        readonly make: (slot: unknown, cid: unknown) => Command;
    };
    readonly setStationPads: {
        readonly params: readonly [Param, Param];
        readonly make: (part: unknown, pads: unknown) => Command;
    };
    readonly setFiringPoint: {
        readonly params: readonly [Param, Param];
        readonly make: (station: unknown, to: unknown) => Command;
    };
    readonly setPartModule: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, cid: unknown) => Command;
    };
    readonly autoUV: {
        readonly params: readonly [Param, Param];
        readonly make: (faces: unknown, opts: unknown) => Command;
    };
    readonly transformUV: {
        readonly params: readonly [Param, Param];
        readonly make: (faces: unknown, t: unknown) => Command;
    };
    readonly splitLengthwise: {
        readonly params: readonly [Param, Param];
        readonly make: (faces: unknown, opts?: unknown) => Command;
    };
    readonly setUVs: {
        readonly params: readonly [Param, Param];
        readonly make: (face: unknown, uvs: unknown) => Command;
    };
    readonly atlasUV: {
        readonly params: readonly [Param, Param];
        readonly make: (faces: unknown, opts: unknown) => Command;
    };
    readonly setEffectUV: {
        readonly params: readonly [Param, Param];
        readonly make: (faces: unknown, mode: unknown) => Command;
    };
    readonly applyLook: {
        readonly params: readonly [Param, Param];
        readonly make: (faces: unknown, look: unknown) => Command;
    };
    readonly setFinish: {
        readonly params: readonly [Param, Param];
        readonly make: (faces: unknown, patch: unknown) => Command;
    };
    readonly setCornerGlow: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (faces: unknown, glow: unknown, at?: unknown) => Command;
    };
    readonly setEffectIntensity: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (faces: unknown, value: unknown, at?: unknown) => Command;
    };
    readonly tieToSystem: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (faces: unknown, system: unknown, opts?: unknown) => Command;
    };
    readonly addSectionLoft: {
        readonly params: readonly [Param, Param];
        readonly make: (spec: unknown, opts?: unknown) => Command;
    };
    readonly addForm: {
        readonly params: readonly [Param, Param];
        readonly make: (shape: unknown, opts?: unknown) => Command;
    };
    readonly setForm: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (part: unknown, shape: unknown, opts?: unknown) => Command;
    };
    readonly redraw: {
        readonly params: readonly [Param];
        readonly make: (part: unknown) => Command;
    };
    readonly setStandsOn: {
        readonly params: readonly [Param, Param];
        readonly make: (part: unknown, on?: unknown) => Command;
    };
    readonly setBothSides: {
        readonly params: readonly [Param, Param];
        readonly make: (part: unknown, on: unknown) => Command;
    };
    readonly addBody: {
        readonly params: readonly [Param, Param];
        readonly make: (shape: unknown, opts?: unknown) => Command;
    };
    readonly setPoints: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (part: unknown, points: unknown, to: unknown) => Command;
    };
    readonly setLines: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (part: unknown, lines: unknown, to: unknown) => Command;
    };
    readonly setAreas: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (part: unknown, areas: unknown, to: unknown) => Command;
    };
    readonly setBody: {
        readonly params: readonly [Param, Param];
        readonly make: (part: unknown, to: unknown) => Command;
    };
    readonly setCutter: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (part: unknown, step: unknown, shape?: unknown) => Command;
    };
    readonly slicePart: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, plane: unknown, opts?: unknown) => Command;
    };
    readonly cutPart: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, cutter: unknown, opts: unknown) => Command;
    };
    readonly addPlates: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (host: unknown, plates: unknown, opts?: unknown) => Command;
    };
    readonly loopCut: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, edge: unknown, opts?: unknown) => Command;
    };
    readonly pushPull: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, region: unknown, opts: unknown) => Command;
    };
    readonly inset: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, region: unknown, opts: unknown) => Command;
    };
    readonly subdivideParts: {
        readonly params: readonly [Param, Param];
        readonly make: (ids: unknown, opts?: unknown) => Command;
    };
    readonly bevelEdges: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, edges: unknown, opts: unknown) => Command;
    };
    readonly filletParts: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (a: unknown, b: unknown, opts: unknown) => Command;
    };
    readonly symmetrizePart: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, sym: unknown) => Command;
    };
    readonly arrayPart: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, spec: unknown, opts?: unknown) => Command;
    };
    readonly bridge: {
        readonly params: readonly [Param, Param, Param, Param];
        readonly make: (id: unknown, endA: unknown, endB: unknown, opts?: unknown) => Command;
    };
    readonly deformPart: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, deform: unknown, range: unknown) => Command;
    };
    readonly decimateParts: {
        readonly params: readonly [Param, Param];
        readonly make: (ids: unknown, opts: unknown) => Command;
    };
    readonly shellPart: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, opts: unknown) => Command;
    };
    readonly moveElements: {
        readonly params: readonly [Param, Param, Param, Param];
        readonly make: (id: unknown, elements: unknown, m: unknown, opts?: unknown) => Command;
    };
    readonly mergePoints: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, elements: unknown, opts: unknown) => Command;
    };
    readonly mergeByDistance: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, opts: unknown) => Command;
    };
    readonly dissolve: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, elements: unknown, opts?: unknown) => Command;
    };
    readonly deleteElements: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, elements: unknown, opts?: unknown) => Command;
    };
    readonly extrudeEdges: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, elements: unknown, opts: unknown) => Command;
    };
    readonly joinFaces: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, elements: unknown, opts?: unknown) => Command;
    };
    readonly joinFlatFaces: {
        readonly params: readonly [Param, Param];
        readonly make: (ids: unknown, opts?: unknown) => Command;
    };
    readonly slideElements: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, elements: unknown, opts: unknown) => Command;
    };
    readonly knifeCut: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, cut: unknown) => Command;
    };
    readonly conformToSurface: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (part: unknown, target: unknown, opts?: unknown) => Command;
    };
    readonly joinParts: {
        readonly params: readonly [Param, Param];
        readonly make: (into: unknown, ids: unknown) => Command;
    };
    readonly separateParts: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, how: unknown) => Command;
    };
    readonly withSymmetry: {
        readonly params: readonly [Param, Param];
        readonly make: (links: unknown, edits: unknown) => Command;
    };
    readonly withLinked: {
        readonly params: readonly [Param, Param];
        readonly make: (groups: unknown, edits: unknown) => Command;
    };
    readonly makeRoom: {
        readonly params: readonly [Param, Param];
        readonly make: (shape: unknown, opts?: unknown) => Command;
    };
    readonly reshapeRoom: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (room: unknown, shape: unknown, opts?: unknown) => Command;
    };
    readonly setRoom: {
        readonly params: readonly [Param, Param];
        readonly make: (room: unknown, patch: unknown) => Command;
    };
    readonly removeRoom: {
        readonly params: readonly [Param, Param];
        readonly make: (room: unknown, opts?: unknown) => Command;
    };
    readonly letDrydockKeep: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (owner: unknown, job: unknown, key: unknown) => Command;
    };
    readonly setRoomEdge: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (room: unknown, edge: unknown, open: unknown) => Command;
    };
    readonly setPlayers: {
        readonly params: readonly [Param];
        readonly make: (players: unknown) => Command;
    };
    readonly refitWalked: {
        readonly params: readonly [Param];
        readonly make: (room: unknown) => Command;
    };
    readonly fitRoomToWalked: {
        readonly params: readonly [Param];
        readonly make: (room: unknown) => Command;
    };
    readonly regenerateInnerWalls: {
        readonly params: readonly [Param, Param];
        readonly make: (room: unknown, opts?: unknown) => Command;
    };
    readonly detachRoomPart: {
        readonly params: readonly [Param, Param];
        readonly make: (room: unknown, part: unknown) => Command;
    };
    readonly setPartRoom: {
        readonly params: readonly [Param, Param];
        readonly make: (ids: unknown, room?: unknown) => Command;
    };
    readonly syncRoomGroups: {
        readonly params: readonly [Param];
        readonly make: (room: unknown) => Command;
    };
    readonly moveRooms: {
        readonly params: readonly [Param, Param];
        readonly make: (rooms: unknown, matrix: unknown) => Command;
    };
    readonly resizeRoom: {
        readonly params: readonly [Param, Param, Param, Param];
        readonly make: (room: unknown, side: unknown, byFt: unknown, opts?: unknown) => Command;
    };
    readonly moveWalls: {
        readonly params: readonly [Param, Param];
        readonly make: (moves: unknown, opts?: unknown) => Command;
    };
    readonly scaleRoom: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (room: unknown, by: unknown, opts?: unknown) => Command;
    };
    readonly splitRoom: {
        readonly params: readonly [Param, Param];
        readonly make: (room: unknown, cut: unknown) => Command;
    };
    readonly mergeRooms: {
        readonly params: readonly [Param, Param];
        readonly make: (rooms: unknown, name?: unknown) => Command;
    };
    readonly pairRooms: {
        readonly params: readonly [Param, Param];
        readonly make: (a: unknown, b: unknown) => Command;
    };
    readonly unpairRooms: {
        readonly params: readonly [Param];
        readonly make: (room: unknown) => Command;
    };
    readonly keepInside: {
        readonly params: readonly [Param, Param];
        readonly make: (inner: unknown, outer?: unknown) => Command;
    };
    readonly adoptRoom: {
        readonly params: readonly [Param, Param];
        readonly make: (parts: unknown, opts?: unknown) => Command;
    };
    readonly addCorridor: {
        readonly params: readonly [Param];
        readonly make: (spec: unknown) => Command;
    };
    readonly editCorridor: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (room: unknown, run: unknown, opts?: unknown) => Command;
    };
    readonly findAnotherWay: {
        readonly params: readonly [Param];
        readonly make: (link: unknown) => Command;
    };
    readonly layBarrierFloor: {
        readonly params: readonly [Param, Param];
        readonly make: (lower: unknown, upper: unknown) => Command;
    };
    readonly addRoomLink: {
        readonly params: readonly [Param];
        readonly make: (spec: unknown) => Command;
    };
    readonly setRoomLink: {
        readonly params: readonly [Param, Param];
        readonly make: (link: unknown, patch: unknown) => Command;
    };
    readonly removeRoomLink: {
        readonly params: readonly [Param];
        readonly make: (link: unknown) => Command;
    };
    readonly closeGap: {
        readonly params: readonly [Param];
        readonly make: (link: unknown) => Command;
    };
    readonly addLiftLink: {
        readonly params: readonly [Param];
        readonly make: (spec: unknown) => Command;
    };
    readonly setLiftLink: {
        readonly params: readonly [Param, Param];
        readonly make: (link: unknown, patch: unknown) => Command;
    };
    readonly addSteps: {
        readonly params: readonly [Param];
        readonly make: (spec: unknown) => Command;
    };
    readonly markEntrance: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (room: unknown, at: unknown, size: unknown) => Command;
    };
    readonly unmarkEntrance: {
        readonly params: readonly [Param];
        readonly make: (link: unknown) => Command;
    };
    readonly addEntrance: {
        readonly params: readonly [Param, Param];
        readonly make: (spec: unknown, down: unknown) => Command;
    };
    readonly addUse: {
        readonly params: readonly [Param, Param];
        readonly make: (room: unknown, spec: unknown) => Command;
    };
    readonly attachUse: {
        readonly params: readonly [Param, Param];
        readonly make: (part: unknown, to?: unknown) => Command;
    };
    readonly berthHere: {
        readonly params: readonly [Param];
        readonly make: (station: unknown) => Command;
    };
    readonly setSolid: {
        readonly params: readonly [Param, Param];
        readonly make: (parts: unknown, how: unknown) => Command;
    };
    readonly keepAboard: {
        readonly params: readonly [Param];
        readonly make: (room: unknown) => Command;
    };
    readonly layCrewPaths: {
        readonly params: readonly [Param];
        readonly make: (opts?: unknown) => Command;
    };
    readonly keepCrewPaths: {
        readonly params: readonly [Param];
        readonly make: (on: unknown) => Command;
    };
    readonly shadeFaces: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, elements: unknown, opts: unknown) => Command;
    };
    readonly markEdges: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, elements: unknown, opts: unknown) => Command;
    };
    readonly pullRoom: {
        readonly params: readonly [Param, Param];
        readonly make: (grab: unknown, to: unknown) => Command;
    };
    readonly roomToBody: {
        readonly params: readonly [Param];
        readonly make: (room: unknown) => Command;
    };
    readonly duplicateRooms: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (rooms: unknown, matrix: unknown, opts?: unknown) => Command;
    };
    readonly arrayRooms: {
        readonly params: readonly [Param, Param];
        readonly make: (rooms: unknown, spec: unknown) => Command;
    };
    readonly unlinkRooms: {
        readonly params: readonly [Param];
        readonly make: (rooms: unknown) => Command;
    };
    readonly groupRooms: {
        readonly params: readonly [Param, Param];
        readonly make: (rooms: unknown, name: unknown) => Command;
    };
    readonly groupParts: {
        readonly params: readonly [Param, Param];
        readonly make: (ids: unknown, name: unknown) => Command;
    };
    readonly setGroup: {
        readonly params: readonly [Param, Param];
        readonly make: (group: unknown, patch: unknown) => Command;
    };
    readonly ungroup: {
        readonly params: readonly [Param];
        readonly make: (group: unknown) => Command;
    };
    readonly setTrimSheet: {
        readonly params: readonly [Param, Param];
        readonly make: (texture: unknown, o: unknown) => Command;
    };
    readonly mapToStrip: {
        readonly params: readonly [Param, Param, Param, Param];
        readonly make: (faces: unknown, texture: unknown, strip: unknown, opts?: unknown) => Command;
    };
    readonly snapToStrip: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (target: unknown, texture: unknown, strip: unknown) => Command;
    };
    readonly setTrimBands: {
        readonly params: readonly [Param, Param];
        readonly make: (texture: unknown, bands: unknown) => Command;
    };
    readonly refitStrip: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (texture: unknown, strip: unknown, opts?: unknown) => Command;
    };
    readonly mapToBest: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (faces: unknown, texture: unknown, opts?: unknown) => Command;
    };
    readonly mirrorTwin: {
        readonly params: readonly [Param, Param];
        readonly make: (part: unknown, opts?: unknown) => Command;
    };
    readonly addScreen: {
        readonly params: readonly [Param, Param];
        readonly make: (sheet: unknown, o: unknown) => Command;
    };
    readonly setScreenStyle: {
        readonly params: readonly [Param, Param];
        readonly make: (name: unknown, style: unknown) => Command;
    };
    readonly setDesignColors: {
        readonly params: readonly [Param, Param];
        readonly make: (set: unknown, opts?: unknown) => Command;
    };
    readonly addMark: {
        readonly params: readonly [Param];
        readonly make: (mark: unknown) => Command;
    };
    readonly setMark: {
        readonly params: readonly [Param, Param];
        readonly make: (part: unknown, patch: unknown) => Command;
    };
    readonly placeDecal: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (texture: unknown, where: unknown, opts?: unknown) => Command;
    };
    readonly copyToDecal: {
        readonly params: readonly [Param, Param];
        readonly make: (parts: unknown, outline: unknown) => Command;
    };
    readonly makeLens: {
        readonly params: readonly [Param, Param, Param, Param];
        readonly make: (parts: unknown, kind: unknown, color: unknown, opts?: unknown) => Command;
    };
    readonly addPanelLines: {
        readonly params: readonly [Param, Param];
        readonly make: (lines: unknown, opts?: unknown) => Command;
    };
    readonly editPanelLines: {
        readonly params: readonly [Param, Param];
        readonly make: (part: unknown, patch: unknown) => Command;
    };
    readonly changePartType: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (part: unknown, targetType: unknown, opts?: unknown) => Command;
    };
    readonly extractFaceToPart: {
        readonly params: readonly [Param, Param, Param, Param];
        readonly make: (part: unknown, faces: unknown, targetType: unknown, opts?: unknown) => Command;
    };
    readonly setPartGroup: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, group: unknown) => Command;
    };
    readonly makeGear: {
        readonly params: readonly [Param, Param];
        readonly make: (ids: unknown, spec?: unknown) => Command;
    };
    readonly setGearMotion: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, spec: unknown) => Command;
    };
    readonly takeOutGear: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, what: unknown) => Command;
    };
    readonly putBackGear: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, opts?: unknown) => Command;
    };
    readonly setGearStep: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, state: unknown, how: unknown) => Command;
    };
    readonly mirrorGear: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, plane?: unknown) => Command;
    };
    readonly makeTurret: {
        readonly params: readonly [Param, Param];
        readonly make: (base: unknown, opts?: unknown) => Command;
    };
    readonly setTurretPoints: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, points: unknown) => Command;
    };
    readonly setTurretGunner: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, gunner: unknown) => Command;
    };
    readonly takeOutTurretPiece: {
        readonly params: readonly [Param, Param];
        readonly make: (id: unknown, piece: unknown) => Command;
    };
    readonly useAsTurretPiece: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (id: unknown, piece: unknown, ids: unknown) => Command;
    };
    readonly clearTurretFrames: {
        readonly params: readonly [Param];
        readonly make: (id: unknown) => Command;
    };
    readonly placeOn: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (ids: unknown, on: unknown, opts?: unknown) => Command;
    };
    readonly arrayContents: {
        readonly params: readonly [Param, Param];
        readonly make: (ids: unknown, spec: unknown) => Command;
    };
    readonly mirrorContents: {
        readonly params: readonly [Param, Param];
        readonly make: (ids: unknown, plane: unknown) => Command;
    };
    readonly alignContents: {
        readonly params: readonly [Param, Param, Param, Param, Param];
        readonly make: (ids: unknown, axis: unknown, to: unknown, ref?: unknown, frame?: unknown) => Command;
    };
    readonly spaceContents: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (ids: unknown, axis: unknown, opts?: unknown) => Command;
    };
    readonly saveRoom: {
        readonly params: readonly [Param, Param, Param];
        readonly make: (rooms: unknown, name: unknown, opts?: unknown) => Command;
    };
    readonly placeRoom: {
        readonly params: readonly [Param, Param, Param, Param];
        readonly make: (lib: unknown, prop: unknown, at: unknown, opts?: unknown) => Command;
    };
    readonly setPropFoot: {
        readonly params: readonly [Param, Param];
        readonly make: (prop: unknown, foot: unknown) => Command;
    };
    readonly bakeRoomLight: {
        readonly params: readonly [Param, Param];
        readonly make: (on: unknown, opts?: unknown) => Command;
    };
    readonly clearBakedLight: {
        readonly params: readonly [Param];
        readonly make: (on: unknown) => Command;
    };
    readonly applyDimFixes: {
        readonly params: readonly [Param, Param];
        readonly make: (room: unknown, keys: unknown) => Command;
    };
    readonly removeDimFix: {
        readonly params: readonly [Param, Param];
        readonly make: (room: unknown, key: unknown) => Command;
    };
    readonly makeWindowFromPart: {
        readonly params: readonly [Param, Param];
        readonly make: (part: unknown, opts?: unknown) => Command;
    };
    readonly setCanopyWindow: {
        readonly params: readonly [Param, Param];
        readonly make: (part: unknown, opts: unknown) => Command;
    };
    readonly wrapHull: {
        readonly params: readonly [Param, Param];
        readonly make: (rooms?: unknown, opts?: unknown) => Command;
    };
    readonly setPrimitive: {
        readonly params: readonly [Param, Param];
        readonly make: (part: unknown, primitive: unknown) => Command;
    };
    readonly convertToForm: {
        readonly params: readonly [Param, Param];
        readonly make: (part: unknown, opts?: unknown) => Command;
    };
};

/** The shapes an edit's faces can be given as (SHAPE_SIGNATURES says what each takes). */
export type ShapeName = 'box' | 'wedge' | 'cylinder' | 'cone' | 'sphere' | 'capsule' | 'torus' | 'extrude' | 'loft' | 'revolve' | 'mesh' | 'sectionLoft' | 'twisted';

/**
 * The undoable Command an edit stands for, for the host's DesignDocument (doc.apply(commandOf(edit))). The edit is
 * checked first: its op must be one of EDIT_OPS, and its arguments plain data of the shapes the edit takes. They are
 * copied, so the command never shares them with the caller; an optional argument given as null counts as left out.
 * Throws SohError, naming the argument, when the edit isn't one. Host only: a Command holds functions.
 */
export declare function commandOf(e: Edit): Command;

/**
 * One Command for several edits, so a document undoes them in one step: doc.apply(commandOfEdits(edits, 'build hatch'))
 * adds one undo entry named `label`, and one undo() takes all the edits back. Every edit is checked and copied when the
 * command is built, as commandOf checks one: a malformed edit throws a SohError naming it ("edit 2 (formatDisk): ...")
 * then, and changing the list or any edit's args afterwards changes nothing. The edits run in turn as applyEdits runs
 * them: all or nothing, and a refusal throws a SohError naming the edit (its suggest kept), with the document unchanged. An empty list
 * is a no-op that adds no undo entry. Host only: a Command holds functions.
 */
export declare function commandOfEdits(edits: readonly Edit[], label: string): Command;

/** One argument of an edit as plain data: its name, the kind of value it takes (see ArgKind), and whether it may be left out. */
export interface EditParam {
    readonly name: string;
    readonly kind: ArgKind;
    readonly optional: boolean;
}

/** A JSON schema as plain data (draft 2020-12 keywords, a plain subset), as EDIT_DOCS gives them. */
export type ParamSchema = CoreParamSchema;

/** One edit for a caller that sees only JSON: a one-line summary, and the JSON schema of each structured argument by name. */
export type EditDoc = CoreEditDoc;

/** Where a prop would stand: the room its room parts take (a door prop's front), a door prop's back, and the sides no room was found for. */
export type PlacedRooms = DeepReadonly<CorePlacedRooms>;
export type PlacingCost = DeepReadonly<CorePlacingCost>;

/** A turret's pieces moveTurretPiece moves on its own: its base, its gun, its gunner screen and its gunner's place. */
export type TurretPiece = CoreTurretPiece;

/** A texture projection the game's designer makes: 'planar' (its Project), 'cylindrical' or 'spherical'. */
export type ProjectMode = CoreProjectMode;

/** transformUV's transform: offset, rotateDeg and scale, and what it moves (target), about where (pivot), on which layer. */
export type UvTransform = DeepReadonly<Omit<CoreUvTransform, 'sources'>> & {
    readonly sources?: SurfaceSources;
};

/** A texture's source as addTexture takes it: a PNG with its path from the design's folder, or a library texture. */
export type AddTextureSource = DeepReadonly<CoreAddTextureSource>;

/** addTexture's options: the depth it is stored at, dither, and whether it repeats (a Surface) or is laid once (a Picture). */
export type AddTextureOptions = DeepReadonly<CoreAddTextureOptions>;

/** The design's texture list: each texture's source, depth, kind and place on the palette, the pinned slots and the repeat size. */
export type SurfaceEntry = DeepReadonly<CoreSurfaceEntry>;

/** One texture of the list (see SurfaceEntry). */
export type SurfaceTexture = DeepReadonly<CoreSurfaceTexture>;

/** Where a texture's picture comes from: a file beside the design, a library texture, or a palette slot's stored image. */
export type TextureSource = DeepReadonly<CoreTextureSource>;

/**
 * The source images a host read from the design's textures folder (tools surfaceSources), by texture id: a Map, or a
 * plain object of PNG bytes (as an edit's arguments carry them). The edits that redraw a picture take them; without
 * one, a texture's stored image stands in.
 */
export type SurfaceSources = ReadonlyMap<string, Uint8Array> | Readonly<Record<string, Uint8Array>>;

/** The texture applyTexture puts on faces: an id of the list ('tex-3'), { library }, or a new picture { png, name?, file?, original?, repeats?, depth?, dither? }. */
export type ApplySource = DeepReadonly<CoreApplySource>;

/** applyTexture's options: the projection, the repeat size in feet, the slot, and the source images. */
export type ApplyTextureOptions = DeepReadonly<Omit<CoreApplyTextureOptions, 'sources'>> & {
    readonly sources?: SurfaceSources;
};

/** Pack's options: the largest sheet side, the shares of the game's limits it may take, and the source images. */
export type PackOptions = DeepReadonly<CorePackOptions> & {
    readonly sources?: SurfaceSources;
};

/** A layer's pixels: 64 px square tiles of straight RGBA, row by row, null where clear. Tiles are never changed in place. */
export type Raster = DeepReadonly<CoreRaster>;

/** A texture's layers, bottom first, their size, and what its sheet was last drawn from. One with `unknown` set is kept as read, and not edited. */
export type PaintStack = DeepReadonly<CorePaintStack>;

/** One layer: 'paint' or 'image' (pixels in a PNG of the textures folder) or 'fill' (a color or a gradient), with its opacity, blend and mask. */
export type PaintLayer = DeepReadonly<CorePaintLayer>;

/** What addLayer takes: the kind, its name, its fill (a fill layer) or PNG (an image layer), and its place from the bottom. */
export type NewLayer = DeepReadonly<Parameters<typeof coreAddLayer>[1]>;

/** A mask as if layer `layer` had it (null: none), laid out on a picture of `size` when that is given and not the layers' own. */
export interface MaskAsIf {
    readonly layer: string;
    readonly mask: LayerPatch['mask'] | null;
    readonly size?: readonly [number, number];
}

/** A color of drawPicture's: red, green, blue and alpha (255 when left out), 0 to 255. */
export type DrawColor = readonly [number, number, number] | readonly [number, number, number, number];
/** A named step's gray as a mask: by name, or its opposite. */
export type DrawMask = string | { readonly step: string; readonly invert?: boolean };
/** A length for both ways, or one across and one down. */
type DrawBoth = number | readonly [number, number];

/** What every step of drawPicture's takes. One with neither color nor ramp isn't drawn: it is there for later steps, by its name. */
interface DrawStepBase {
    readonly name?: string;
    /** Laid as strongly as the step's gray says. */
    readonly color?: DrawColor;
    /** The gray picks the color: 2 to 32 places from 0 to 1, rising. In place of `color`. */
    readonly ramp?: readonly (readonly [number, DrawColor])[];
    readonly blend?: 'normal' | 'multiply' | 'screen' | 'overlay';
    readonly opacity?: number;
    /** Where it is laid, and its gray for later steps with it; several are multiplied. */
    readonly mask?: DrawMask | readonly DrawMask[];
}
/** A shape round its own place, which is [0, 0] for `points`. */
interface DrawShape {
    readonly shape: 'box' | 'ellipse' | 'polygon' | 'path';
    /** Of a box or an ellipse: width and height. */
    readonly size?: DrawBoth;
    /** A box's corner radius. */
    readonly corner?: number;
    readonly points?: readonly (readonly [number, number])[];
    /** Of a path. */
    readonly width?: number;
    readonly closed?: boolean;
    /** Only a rim this wide, inside the edge. */
    readonly outline?: number;
    readonly soft?: number;
    readonly seed?: number;
}
/** A step of drawPicture's. `vary` (0 to 1) gives each line, thread or shape a gray of its own from 1 - vary to 1; `soft` is the length an edge fades over. */
export type DrawStep = DrawStepBase & (
    | { readonly kind: 'fill' }
    /** 0 at `from`, 1 at `to`; `round`: from the middle out to the rim. */
    | { readonly kind: 'gradient'; readonly from: readonly [number, number]; readonly to: readonly [number, number]; readonly round?: boolean }
    /** `size`: how large a blotch is. 'ridges' are thin light lines, 'cells' patches of one gray each, 'edges' the borders between them, dark. */
    | { readonly kind: 'noise'; readonly size: DrawBoth; readonly form?: 'soft' | 'ridges' | 'cells' | 'edges'; readonly octaves?: number; readonly seed?: number }
    /** `angle` in degrees, clockwise: 0 runs across, 90 down. */
    | { readonly kind: 'lines'; readonly spacing: number; readonly width?: number; readonly angle?: number; readonly profile?: 'flat' | 'round' | 'ramp'; readonly shift?: number; readonly soft?: number; readonly vary?: number; readonly seed?: number }
    /** Pairs are [of the threads that run down, of those that run across]. A down thread goes over `over`, then under `under`, and the next one is `shift` threads on. */
    | { readonly kind: 'threads'; readonly spacing: DrawBoth; readonly width?: DrawBoth; readonly over?: number; readonly under?: number; readonly shift?: number; readonly show?: 'both' | 'down' | 'across'; readonly soft?: number; readonly vary?: number; readonly seed?: number }
    /** At places, or on a grid over the whole picture (`every`), every second row moved by `shift`. */
    | (DrawShape & { readonly kind: 'shape'; readonly at?: readonly [number, number] | readonly (readonly [number, number])[]; readonly every?: DrawBoth; readonly shift?: number; readonly turn?: number; readonly vary?: number })
    /** `count` of the shape strewn by the seed; `grow`, `turn` and `tone` are [least, most]. `where`: a step's name: the lighter its gray, the likelier one stands there. */
    | (DrawShape & { readonly kind: 'scatter'; readonly count: number; readonly grow?: readonly [number, number]; readonly turn?: number | readonly [number, number]; readonly tone?: readonly [number, number]; readonly where?: string })
    /** `of`, here and below: the step whose gray is changed; left out, the picture so far. */
    | { readonly kind: 'blur'; readonly of?: string; readonly by: DrawBoth }
    /** `from`'s dark and light become `to`'s; the same number twice in `from` is a hard threshold; `middle` over 1 lifts the middle grays. */
    | { readonly kind: 'levels'; readonly of?: string; readonly from?: readonly [number, number]; readonly to?: readonly [number, number]; readonly middle?: number }
    /** Moved by soft noise, `by` at most. */
    | { readonly kind: 'warp'; readonly of?: string; readonly by: DrawBoth; readonly size: DrawBoth; readonly octaves?: number; readonly seed?: number }
);
/** What drawPicture draws. */
export interface DrawnFrom {
    readonly width: number;
    readonly height: number;
    /** With it every length is in inches. */
    readonly pxPerFt?: number;
    readonly repeats?: boolean | 'across' | 'down';
    readonly steps: readonly DrawStep[];
}
/** What drawPicture answers. */
export interface DrawnPicture {
    readonly png: Uint8Array;
    readonly size: readonly [number, number];
    readonly colors: number;
    readonly bytes: number;
    readonly notes: readonly string[];
    readonly preview?: { readonly whole: Uint8Array; readonly piece?: Uint8Array };
}

/** What setLayer changes: a layer's name, visible, opacity, blend, mask (null takes it off) and fill; each left out stays. */
export type LayerPatch = DeepReadonly<CoreLayerPatch>;

/** What committedSheets answers: the design to save, what to tell the user of the sheets just drawn, and the textures whose sheet couldn't be (with why, as the end of a sentence). */
export interface CommittedSheets {
    readonly design: Design;
    readonly notes: readonly string[];
    readonly uncommitted: readonly {
        readonly texture: string;
        readonly name: string;
        readonly why: string;
    }[];
}

/** What keeps a texture's layers from being drawn: what is wrong, the layers it is about (ids, bottom first) and why, as the end of a sentence about the texture. */
export interface TroubledLayers {
    /** 'gone' or 'unknown' is about the layers as a whole; 'missing' (pixels or a font not loaded), 'size', 'color' and 'recipe' (a text or a display that can't be drawn) about those named. */
    readonly kind: 'gone' | 'unknown' | 'missing' | 'size' | 'color' | 'recipe';
    readonly layers: readonly string[];
    readonly why: string;
}

/** A paint stack drawn a tile at a time (stackDrawer). */
export type StackDrawer = CoreTileDrawer;

/** A layer's face-set mask (a byte a texel) and gradient (RGBA) over its texture's whole picture, rows top first (laidLayers). */
export type LaidLayer = CoreLaidLayer;

/** A texture painted in layers whose place can't be its own: `why` is the end of a sentence about its sheet (misplacedLayers). */
export interface MisplacedLayers {
    readonly texture: string;
    readonly name: string;
    readonly slot: number;
    readonly why: string;
}

/** What changed in one layer file's pixels: its size and the tiles that differ, by place; 0 x 0 for a file that is gone. */
export type PixelDelta = DeepReadonly<CorePixelDelta>;

/** What a host gives for a layer's file: its bytes, 'missing' when it can't be read, or 'many' when it wasn't read as the design has too many. */
export type LayerBytes = CoreLayerBytes;

/** A layer file the user should know of, the texture that shows it, and why: layerNotes puts it in words. */
export type LayerTrouble = DeepReadonly<CoreLayerTrouble>;

/** Which UVs an edit or query reads: the faces' own ('base') or their effect UVs ('effect'). */
export type UvLayer = CoreUvLayer;

/** A seam marked (on) or cleared (off) by hand for the next unwrap: an edge by its two end positions. */
export type PendingSeam = DeepReadonly<CorePendingSeam>;

/** A corner pinned in UV: every corner of the part (state) at `at` showing `uv` on `layer`. */
export type UvPin = DeepReadonly<CoreUvPin>;

/** One corner of a face: its part, state, face, and corner in tris order (3 a triangle). */
export type UvCornerRef = DeepReadonly<CoreUvCornerRef>;

/** A UV island: faces of one mesh joined where their UVs agree; its id is `<part>/<state or ->/<lowest face>/<b|e>`. */
export type Island = DeepReadonly<CoreIsland>;

/** Unwrap's method: 'conformal' (the default), the game's 'facing', 'face' and 'edges', or 'view'. */
export type UnwrapMethod = CoreUnwrapMethod;

/** Unwrap's options. */
export type UnwrapOptions = DeepReadonly<Omit<CoreUnwrapOptions, 'sources'>> & {
    readonly sources?: SurfaceSources;
};

/** Pack islands' options. */
export type PackIslandsOptions = DeepReadonly<Omit<CorePackIslandsOptions, 'sources'>> & {
    readonly sources?: SurfaceSources;
};

/** What Pack islands did to a texture. */
export type IslandPackReport = DeepReadonly<CoreIslandPackReport>;

/** What a UV edit acts on: faces, islands by id, or corners. */
export type UvTarget = readonly UvSelection[] | {
    readonly islands: readonly string[];
} | {
    readonly corners: readonly UvCornerRef[];
};

/** A 3D edge of a part by its ends, for stitchUVs. */
export type UvEdge = DeepReadonly<CoreUvEdge>;

/** A projection placed by hand: kind, center, axis, up and size. */
export type HandProjection = DeepReadonly<CoreHandProjection>;

/** A strip of a texture: its id, its rows as V, the feet one repeat covers along U. */
export type StripSpec = DeepReadonly<CoreStripSpec>;

/** Whose sheet Auto density sizes: the hull's or a kit piece's. */
export type DensityRole = CoreDensityRole;

/** What Auto density chose. */
export type AutoDensity = DeepReadonly<CoreAutoDensity>;

/** The atlas's options. */
export type AtlasOptions = DeepReadonly<Omit<CoreAtlasOptions, 'sources'>> & {
    readonly sources?: SurfaceSources;
};

/** What an atlas would do (planAtlas), its sheet as a PNG. */
export type AtlasPlan = DeepReadonly<CoreAtlasPlan> & {
    readonly png: Uint8Array;
};

/** One picked face's texel density and stretch, with the density Auto aims at for its part (faceFigures). */
export type FaceFigures = DeepReadonly<CoreFaceFigures>;

/** A texture picked faces show: a picture or not, and whether moving its UVs changes how it looks (faceTextures). */
export type FaceTexture = DeepReadonly<CoreFaceTexture>;

/** seamEdges(design, companion, faces, layer?): the edges picked faces share that aren't joined: 'break' (UVs differ), 'marked' or 'cleared' by hand. */
export declare function seamEdges(d: Design, c: Companion, faces: readonly UvSelection[], layer?: UvLayer | null): readonly {
    readonly part: number;
    readonly state?: number;
    readonly a: Vec3;
    readonly b: Vec3;
    readonly kind: 'break' | 'marked' | 'cleared';
}[];

/** One edge of seamEdges' answer. */
export type SeamEdge = ReturnType<typeof seamEdges>[number];

/** The palette as the Surface workspace shows it (paletteReport). */
export type PaletteReport = DeepReadonly<CorePaletteReport>;
export type RoomOffer = DeepReadonly<CoreRoomOffer>;
export type RoomOffers = DeepReadonly<CoreRoomOffers>;

/** What Pack would do (planPack): its sheets as PNGs, not images. */
export type PackPlan = DeepReadonly<Omit<CorePackPlan, 'edits' | 'sheets'>> & {
    readonly edits: readonly Edit[];
    readonly sheets: readonly {
        readonly slot: number;
        readonly png: Uint8Array;
        readonly pieces: readonly {
            readonly id: string;
            readonly rect: readonly [number, number, number, number];
        }[];
    }[];
};

/** A compressor as the game's size check calls zstd: the frame of `bytes` at `level`. previewImage takes one. */
export type ImageCompressor = CoreImageCompressor;

/** An image's import preview (previewImage): the stored PNG and what it costs, whether the change shows, the kind guess. */
export type ImagePreview = Omit<CoreImagePreview, 'image'>;

/** storedStates's answer: a door's or landing gear's stored states (ascending, each with whether it has no faces), its stored state, and the state Finalize leaves it in. */
export type StoredStates = CoreStoredStates;

/** A helper a rebuild of makeDoor can add to a door that lacks it: its doorway void, hull void, walk path or switches. */
export type DoorAddedPart = CoreDoorAddedPart;

/** A volume the game's dialog gives a slider: the fixed systems by name, and each bay and FTL drive by its part id ('bay:263'). */
export type VolumeKey = CoreVolumeKey;

/** One volume: its key and whole cubic meters. */
export type Allocation = DeepReadonly<CoreAllocation>;

/** Volumes after the game's rule: the new list, and what moved, in the same order (cubic meters gained, or lost when negative). */
export type Rebalanced = DeepReadonly<CoreRebalanced>;

/** One of the six modules a spacecraft holds in its properties. */
export type DesignModuleSlot = CoreDesignModuleSlot;

/** A station's, console's or turret's module and what fits it (partModule). */
export type PartModule = DeepReadonly<CorePartModule>;

/** A job a station, console or turret does. */
export type CrewJob = CoreCrewJob;

/** One station, console or turret in crewRoles: its job, name, room, module and the problems that name it. */
export type CrewRow = DeepReadonly<CoreCrewRow>;

/** What the ship's systems make of a door: hull door, remote bits, lift stop, launcher door. */
export type CrewDoor = DeepReadonly<CoreCrewDoor>;

/** Who crews the ship (crewRoles). */
export type CrewRoles = DeepReadonly<CoreCrewRoles>;

/** A ship module from the catalog: its id, name, system, slot, and the figures and rules that depend on which module it is. */
export type ModuleInfo = DeepReadonly<CoreModuleInfo>;

/** Where a design holds a module: one of the six design-level slots, a station or console, or a turret. */
export type ModuleSlot = CoreModuleSlot;

/** The ship report as the game's report reads it (ShipReport). */
export type ShipReport = DeepReadonly<CoreShipReport>;

/** The report's combat and damage figures (combatReport). */
export type CombatValues = DeepReadonly<CoreCombatValues>;

/** A section of the game's report. */
export type ReportSection = CoreReportSection;

/** One line of the game's report as it prints it, with its key, indent and color; `from: 'drydock'` marks Drydock's own. */
export type ReportLine = DeepReadonly<CoreReportLine>;

/** The companion's Systems entry: the chosen quality, and keys this version doesn't know. */
export type SystemsEntry = DeepReadonly<CoreSystemsEntry>;

/** The two part types Shift+A adds a shape as. */
export type NewPartType = CoreNewPartType;

/** The companion's rooms record (Interior I1): each room and link, and the parts Drydock made for them. Feet. */
export type RoomsEntry = DeepReadonly<RoomsEntry_>;

/** A room as the record keeps it: its name, frame (room to ship), seen and walked spaces, light, gravity, uses, and owned parts. */
export type RoomRecord = DeepReadonly<RoomRecord_>;

/** A link between rooms (a door, opening, window, lift, ladder, stairs, slope or hull entrance), its ends and owned parts. */
export type RoomLink = DeepReadonly<RoomLink_>;

/** What a room's walls enclose, or where people can be: drawn pieces, a corridor's run, a model as it is, the hull's own inside, or a fit to a model. */
export type Space = DeepReadonly<Space_>;

/** A piece of a drawn room: an outline in plan, a floor and a ceiling. */
export type Piece = DeepReadonly<Piece_>;

/** A corner of an outline in plan, and the bulge (tan(angle/4)) of the arc to the next one. */
export type Corner = DeepReadonly<Corner_>;

/** A corridor's path, leg by leg. */
export type Run = DeepReadonly<Run_>;
export type RunShape = DeepReadonly<RunShape_>;
export type RunSection = DeepReadonly<RunSection_>;

/** One leg of a corridor's path. */
export type Leg = DeepReadonly<Leg_>;

/** Some pieces of a room with a light of their own. */
export type LightArea = DeepReadonly<LightArea_>;

/** Some pieces of a room with a gravity of their own. */
export type GravityArea = DeepReadonly<GravityArea_>;

/** Which way is down: one way, toward or away from a point, line or curve, or square to the floor. */
export type GravityDown = DeepReadonly<GravityDown_>;

/** How a walked space is fitted to a model (FIT_DEFAULTS). */
export type FitOptions = DeepReadonly<FitOptions_>;

/** An end of a link: a place in a room, or outside. */
export type LinkEnd = DeepReadonly<LinkEnd_>;

/** Why a link's two sides aren't joined, and where. */
export type Gap = DeepReadonly<Gap_>;

/** The reasons a link can be a gap for. */
export type GapReason = GapReason_;

/** A part Drydock made (or found) for a room or link, and what it wrote. */
export type OwnedPart = DeepReadonly<OwnedPart_>;

/** What an owned part does for its room or link. */
export type OwnedJob = OwnedJob_;

/** What an owned part is now: follows (Drydock's, rebuilt as the room changes), edited (the user's), not made here, deleted. */
export type OwnedState = CoreOwnedState;

/** A section as JSON: a list of [u, v] points, or a named form ({ roundedRect }, { ellipse }, { spline }, { mirror }, { chamfered }; see sectionLoft). */
export type ProfileSpec = DeepReadonly<ProfileSpec_>;

/** A section loft as JSON: sections along a world axis, on given frames, or along a path (see sectionLoft). */
export type SectionLoftSpec = DeepReadonly<SectionLoftSpec_>;

/** A slicing plane: a point on it and its normal (any length); a trim removes the side the normal points to. */
export type Plane = DeepReadonly<Plane_>;

/** How sliceFaces and slicePart slice: mode 'trim' or 'split', within (split only) and capAttributes (see sliceFaces). */
export type SliceOptions = DeepReadonly<SliceOptions_>;

/** What sliceFaces made: the faces (caps last), corners snapped onto the plane, faces cut, and cap faces made. */
export type Sliced = DeepReadonly<Sliced_>;

/** A frame for a section: origin, and unit u and v square to each other; the section's normal is u × v. */
export type Frame = DeepReadonly<HullFrame>;

/**
 * What cutPart cuts with: { shapes: [{ shape, args }, ...] } (a closed solid, built as an edit's faces are), { faces },
 * { part } (a Hull or Mesh part), or { profile, frame, depth, standoff? }: the section `profile` on `frame` made a prism
 * square to it, from `standoff` feet outside the frame's plane (along u × v, 1 by default) to `depth` feet inside.
 */
export type CutterSpec = {
    readonly shapes: readonly {
        readonly shape: string;
        readonly args: readonly unknown[];
    }[];
} | {
    readonly faces: readonly Face[];
} | {
    readonly part: number;
} | {
    readonly profile: ProfileSpec;
    readonly frame: Frame;
    readonly depth: number;
    readonly standoff?: number;
};

/** How cutPart cuts: mode, faceAttributes, keepCutter and mergeFlat (see cutPart). */
export interface CutOptions {
    readonly mode: 'pocket' | 'hole' | 'subtract' | 'intersect' | 'union';
    readonly faceAttributes?: DeepReadonly<FaceAttributesPatch>;
    readonly keepCutter?: boolean;
    readonly mergeFlat?: boolean | {
        readonly maxDeg: number;
    };
    readonly state?: number;
}

/** Options for addSectionLoft: part type, group, part to replace, flatColor, clearCuts, and state. */
export interface HullPartOptions {
    readonly type?: 'Hull' | 'Mesh';
    readonly group?: string;
    readonly replace?: number;
    readonly flatColor?: boolean;
    readonly clearCuts?: boolean;
    readonly state?: number;
}

/** Options for conformToSurface: optional face selector, offset, thickness, direction, and maxDistance. */
export interface ConformOptions {
    readonly faces?: FaceSelector;
    readonly offset?: number;
    readonly thickness?: number;
    readonly direction?: Vec3;
    readonly maxDistance?: number;
    readonly state?: number;
}

/** Glass projection style for a 3D canopy window: 'flush' (cut-out hull skin) or 'canopy' (raised exterior dome). */
export type CanopyStyle = 'flush' | 'canopy';

/** Options for makeWindowFromPart: optional room, opacity, cutHull, keepSource, and style. */
export interface MakeWindowOptions {
    readonly room?: string | number;
    readonly opacity?: number;
    readonly cutHull?: boolean;
    readonly keepSource?: boolean;
    readonly style?: CanopyStyle;
}

/** Options for setCanopyWindow: optional cutHull, opacity, room (null clears the room group), and style. */
export interface SetCanopyWindowOptions {
    readonly cutHull?: boolean;
    readonly opacity?: number;
    readonly room?: string | number | null;
    readonly style?: CanopyStyle;
}

/** Options for wrapHull: optional paddingFt, sections, style, flatColor, and name. */
export interface WrapHullOptions {
    readonly paddingFt?: number;
    readonly sections?: number;
    readonly style?: 'loft' | 'shrinkwrap';
    readonly flatColor?: boolean;
    readonly name?: string;
}

export interface ConvertToFormOptions {
    readonly axis?: 'x' | 'y' | 'z';
    readonly sections?: number;
    readonly corners?: number;
    readonly smooth?: boolean;
}

/** A ship system or design module slot accepted by modulesForSystem. */
export type ModuleSystemName =
    | DesignModuleSlot
    | 'shield'
    | 'ftl'
    | 'weapon'
    | 'weaponBay'
    | 'turret'
    | 'transporter'
    | 'sensor'
    | 'medic';

/** One ray to cast against a part's surface (sampleSurface). */
export interface SurfaceRay {
    readonly origin: Vec3;
    readonly dir: Vec3;
}

/** Where a ray hits a part's surface (sampleSurface). */
export interface SurfaceHit {
    readonly point: Vec3;
    readonly normal: Vec3;
    readonly face: number;
    readonly distance: number;
}

/** One named crease edge for subdivideParts/subdivideFaces, with optional weight in 0..=1. */
export type CreaseEdge = DeepReadonly<CreaseEdge_>;

/**
 * A raised plate on a hull's skin: `outline` (a section, as a loft's) in `frame`'s (u, v), projected along -(u × v)
 * onto the host. `lift` is its height above the skin and `sink` how deep its base goes below it (lift by default). A
 * 'plate' (the default) has walls rising at `chamferDeg` (45 by default, 90 for upright walls) to its top; a 'block'
 * has upright walls and a top chamfer of `chamfer` (lift / 4 by default). Feet and degrees.
 */
export type PlateSpec = DeepReadonly<PlateSpec_>;

/** Where addPlates puts the plates: into (a Hull or Mesh part to append to) or group (the new part's), and faceAttributes. */
export interface PlatesOptions {
    readonly into?: number;
    readonly group?: string;
    readonly faceAttributes?: DeepReadonly<FaceAttributesPatch>;
    readonly state?: number;
}

/**
 * An edge of a part: { a, b }, its two corners (each within 0.003 mm of one), or { near }, the edge nearest a point (not
 * the diagonal between two triangles that count as one four-sided face).
 */
export type EdgeRef = DeepReadonly<EdgeRef_>;

/** How many loops loopCut and loopCutFaces cut (count, 1 by default, at most 64), or where one goes (at, 0 to 1). */
export type LoopCutOptions = DeepReadonly<LoopCutOptions_>;

/**
 * Faces of a part: { faces: [i, ...] }, { seed, maxAngleDeg? } (grown from one face across bends under 20 degrees by
 * default), { box: [low, high] } or { like, by } (the faces alike to the faces `like` names, by 'paint', 'material' or
 * 'attributes', as similarFaces finds them).
 */
export type FaceSelector = DeepReadonly<FaceSelector_>;

/** How pushPull and pushPullFaces move faces: distance in feet (positive outward), direction ('normals' or [x, y, z]), walls ('flat' or 'smooth'), segment (walls also where the faces beside would stretch). */
export type PushPullOptions = DeepReadonly<PushPullOptions_>;

/** How inset and insetFaces inset faces: width in feet (above 0), mode ('region', the default, or 'each'). */
export type InsetOptions = DeepReadonly<InsetOptions_>;

/**
 * How subdivideParts and subdivideFaces subdivide: levels (1 by default, at most 4), mode ('smooth', the default, or
 * 'flat'), creaseDeg (edges bent more than this stay sharp; 40 by default), creases (edges kept sharp by name) and
 * maxTriangles (the most the result may have).
 */
export type SubdivideOptions = DeepReadonly<SubdivideOptions_>;

/**
 * The edges a bevel takes: { edges: [EdgeRef, ...] }, named; or { sharperThanDeg, within? }, every edge whose two faces
 * bend more than that many degrees (1 up to 180), only those with both corners inside the box `within` ([low, high])
 * where it is given (left out: no box). The box takes every such edge with both corners inside it, short
 * uprights included, not only those along a rim. By angle it picks the edges of the faces as Drydock's tools see them:
 * where two triangles pair into a four-sided face (they bend under 40 degrees, as loop cut and subdivision treat them),
 * their shared edge is that face's diagonal and is never picked by angle. To bevel such an edge, name it in `edges`.
 */
export type EdgeSelector = DeepReadonly<EdgeSelector_>;

/** How bevelEdges and bevelFaces bevel: width in feet (how far each face beside an edge is cut back), segments (a round's, 1 to 32) and profile ('round' or 'chamfer'). */
export type BevelOptions = DeepReadonly<BevelOptions_>;

/**
 * How filletParts and filletFaces fillet: the radius in feet and, optionally, how many steps each section takes (1 to
 * 64) and whose paint the strip takes ('a', the default: the first part's; 'b': the second's; 'split': each part's on
 * its own half).
 */
export type FilletOptions = DeepReadonly<CoreFilletOptions>;

/**
 * How bridge and bridgeFaces build the tube: segments (rows of faces along it; 1 by default, or for 'smooth' enough
 * that each step turns at most 20 degrees), curve ('straight', the default, or 'smooth'), strength (how far a smooth
 * rail's handles reach, 1 by default), twist (points the pairing is turned from the best match, 0 by default) and
 * faceAttributes (set on the tube's faces over those it takes from end A).
 */
export type BridgeOptions = DeepReadonly<BridgeOptions_>;

/** One end of the bridge edit: { part?, region: FaceSelector } (faces, removed) or { part?, opening: EdgeRef } (an open loop). */
export type BridgeEnd = DeepReadonly<CoreBridgeEnd>;

/** One end for bridgeFaces: { region: [face indices] } or { opening: EdgeRef }. */
export type BridgeEndFaces = DeepReadonly<BridgeEndFaces_>;

/**
 * A deformer: { taper: { scale } } (a number, or [across1, across2] on a world axis: x→(y, z), y→(z, x), z→(x, y)),
 * { twist: { angleDeg } } or { bend: { angleDeg, toward } } (toward made square to the axis; a negative angle bends away).
 */
export type DeformSpec = DeepReadonly<DeformSpec_>;

/** Where a deformer acts: from `from` to `to` (feet) along `axis` ('x', 'y', 'z' or a direction) from `through` (the origin by default); ease 'linear' (the default) or 'smooth', taper and twist only. */
export type DeformRange = DeepReadonly<DeformRange_>;

/** What deformFaces made: the faces, the moved quads now two triangles, the corner normals pulled in, and the edges too coarse for the turn (place and degrees). */
export type Deformed = DeepReadonly<Deformed_>;

/**
 * How decimateParts and decimateFaces decimate: target ({ triangles }, the parts' total; { ratio }, a share above 0
 * and below 1; or { maxErrorFt }, as far as that bound allows), maxErrorFt (the bound a triangles or ratio target is
 * kept within, 1 cm by default), creaseDeg (edges bent more than this stay; 40 by default), locked (points that stay)
 * and, for the edit, keepJoins (points on another Hull or Mesh part stay; true by default).
 */
export type DecimatePartsOptions = DeepReadonly<CoreDecimatePartsOptions>;

/** What decimateFaces made: the faces, the triangles before and after, how far the surface moved in feet, and why it stopped ('target', 'error' or 'no-collapse'). */
export type Decimated = DeepReadonly<Decimated_>;

/**
 * How shellPart and shellFaces give a surface its thickness: thickness (feet, above 0), side ('in', the default:
 * behind the faces; 'out': in front; 'both': half each way) and rim ('flat', the default, or 'smooth').
 */
export type ShellOptions = DeepReadonly<ShellOptions_>;

/** What shellFaces made: the faces, and how many rims (one ring round each open loop). */
export type Shelled = DeepReadonly<Shelled_>;

/**
 * How moveElements moves points: clip (symmetry planes, each { axis?, at?, keep? } as symmetrizePart takes one, no
 * twin; a point within SNAP_FT of one keeps its coordinate across it) and uv ('keep', the default: each corner keeps
 * its UV, so the texture stretches with the move; 'correct': the moved corners take the UV the old surface had where
 * they land, so the texture stays put and the points slide over it); and falloff (proportional editing: see Falloff).
 */
export type MoveElementsOptions = DeepReadonly<MoveElementsOptions_>;

/**
 * Proportional editing in a moveElements: every point within `reach` feet of those named takes a share of the move, by its
 * distance and `shape`; with `connected` the distance runs over the surface. A turn is shared by its angle, the shorter way
 * round. Reach 0 is a plain move.
 */
export type Falloff = DeepReadonly<Falloff_>;
export type { FalloffShape } from './build/hull/falloff';

/** How slideElements slides: factor along each point's rail, side (which way is ahead), even, flip, clamp (on by default) and clip. */
export type SlideOptions = DeepReadonly<SlideOptions_>;

/** What knifeCut cuts: lines over the surface, each seen from an `eye` or `along` a direction. */
export type KnifeCut = DeepReadonly<KnifeCut_>;
export type KnifeLine = DeepReadonly<KnifeLine_>;

/** Where mergePoints puts the points: 'centre', 'first', 'last' or 'collapse'. */
export type MergeAt = MergeAt_;

/** How separateParts picks the faces: `{ elements }` (MeshElements) or `{ loose: true }`. */
export type SeparateHow = DeepReadonly<CoreSeparateHow>;

/**
 * Where a symmetry's plane is and what it does: axis ('x', the default, 'y' or 'z', square to the plane), at (where the
 * plane crosses the axis, feet; 0 by default), keep ('positive', the default, or 'negative': the side kept and
 * mirrored) and, for symmetrizePart only, twin (a part id, or 'new').
 */
export type SymmetrySpec = DeepReadonly<SymmetrySpec_>;

/**
 * Copies along a line or round an axis: { line: { count, step } } (each copy `step` [x, y, z] feet further on than the
 * one before) or { radial: { count, axis, through?, sweepDeg? } } (each turned about the line through `through`, the
 * origin by default, along `axis` ('x', 'y', 'z' or a direction [x, y, z]); by 360 / count degrees each when `sweepDeg`
 * is 360 (the default), else spread over `sweepDeg` with a copy at both ends). The count is 2 to MAX_ARRAY_COUNT, the
 * original being the first copy.
 */
export type ArraySpec = DeepReadonly<ArraySpec_>;

/**
 * A link for withSymmetry: the part kept symmetric and its plane, as symmetrizePart's: { part, axis?, at?, keep?, twin? },
 * where twin is a numbered Hull or Mesh part that is to follow as the mirror image ('new' isn't allowed here).
 */
export type SymmetryLink = DeepReadonly<SymmetryLink_>;

/**
 * Parts that are linked copies (duplicateLinked): { parts: [{ id, matrix }, ...] }, two or more Hull or Mesh parts, each
 * placed by its matrix against the group's first shape, as the companion's `links` keeps them.
 */
export type LinkGroup = DeepReadonly<CoreLinkGroup>;

/** A part's mirror plane: square to `axis` at `at` feet, keeping the `keep` half (the shape of a live symmetry entry). */
export type MirrorPlane = MirrorPlane_;

/** One point's turn as profileBends reports it. */
export type ProfileBend = DeepReadonly<ProfileBend_>;

/** How booleanFaces combines two solids: 'difference' (a less b), 'intersect' or 'union'. */
export type BooleanMode = BooleanMode_;

/** Options for booleanFaces: newFaces ('own', or { fromCut: a setFaceAttributes patch }) and what (begins refusals). */
export type BooleanOptions = DeepReadonly<BooleanOptions_>;

/** What booleanFaces gave: the faces, each one's solid, the seams, and what the repair did. */
export type BooleanResult = DeepReadonly<BooleanResult_>;

/** Options for mergeFlatFaces: maxDeg, the most a face may turn from its region's first face (0.3 by default, at most 5). */
export type MergeFlatOptions = DeepReadonly<MergeFlatOptions_>;

/** What mergeFlatFaces gave: the faces and the points it dropped. */
export type MergedFlat = DeepReadonly<MergedFlat_>;

/** Elements of one Hull or Mesh part, for the edit-mode edits: { points } (each within FUZZ of a corner of the part), { edges } (EdgeRefs), or any face selector. */
export type MeshElements = DeepReadonly<MeshElements_>;

/**
 * A part's welded view (meshTopology): its points, its edges (no diagonal across a four-sided face), each stored face's
 * corners in drawn order, each stored face's triangles as point ids, and each face's partner as one quad, or null.
 */
export type MeshTopology = DeepReadonly<MeshTopology_>;

/** How faces are alike (similarFaces, the { like, by } face selector): 'paint', 'material' (the palette slot shown) or 'attributes' (every stored setting). */
export type SimilarBy = SimilarBy_;

/** What symmetrizeFaces gave: the faces, the faces dropped, the seam points shared, the corners snapped, and notes. */
export type Symmetrized = DeepReadonly<Symmetrized_>;

/**
 * allChecks(design, options?): checkDesign with operatorNotes(design) added after its problems, so one call gives every
 * check. Takes the options checkDesign takes ({ shapeNotes: true } adds the shape notes); SohError for any other. The
 * operator notes are severity 'note' and never block finalize, so finalizeBlocked and complete are checkDesign's. The
 * result is cached per design and must not be mutated (see the file header).
 */
export declare function allChecks(d: Design, opts?: {
    shapeNotes?: boolean;
    exactCompressed?: boolean;
}): CheckResult;

/**
 * checkDelta(before, after): which problems the later check added and which it resolved, matched by problemKey, with
 * the number in both: { added, resolved, unchanged }. Problems with the same key are counted, not merged: two before
 * and one after is one resolved.
 */
export declare function checkDelta(before: readonly Problem[], after: readonly Problem[]): CheckDelta;

/** One texture palette slot in slotReport: what it holds, the faces using it and what its image costs. */
export type SlotRow = CoreSlotRow;

/** The texture generators generateTexture runs. */
export type TextureKind = TextureKindName;

/**
 * generateTexture's options for each kind (see generateTexture): every name a kind takes and the kind of value. Any
 * other name is refused, and so is a value of the wrong kind, naming the field.
 */
export type TextureOptions = TextureOptionsByKind;

/** renderScreen's options (see renderScreen). Any other name is refused, and so is a value of the wrong kind, naming the field. */
export type ScreenOptions = ScreenOptionBag;

/** A bake material as fields: { colour }, { pattern: 'hullPlating', panelFt?, seed?, tone? } or { image, tileFt, tint? }. */
export type AtlasMaterialSpec = CoreAtlasMaterialSpec;

/** A bake marking as fields: { image, at, up, normal, sizeFt, depthFt? }, AtlasMark's. */
export type AtlasMarkSpec = CoreAtlasMarkSpec;

/** What ownPicture, ownTextureImage, designerFaces and faceColours take: which pictures icon parts show. */
export interface PictureOptions {
    /** A Sketch part's image bytes (a PNG or BMP the caller read from sketchPath). */
    readonly sketch?: Uint8Array;
    /** 'drydock' (the default): icon parts show Drydock's own icons, a spot's commodity as a badge; 'game': the game designer's pictures. */
    readonly iconParts?: IconParts;
}

/** What designerFaces gives: the faces, each one's palette slot, and whether the part's own picture covers it. */
export interface DesignerFaces {
    readonly faces: readonly Face[];
    readonly slots: readonly number[];
    readonly own: readonly boolean[];
    /** Whether the face draws at full self-illumination whatever it stores: every face of a screen, panel or station, and a turret's stored gunner screen. */
    readonly lit: readonly boolean[];
}

/** What faceColours takes beside a picture's options: the effect state, clock and time its `effect` is read at. */
export interface FaceColourOptions extends PictureOptions {
    /** 'live' (the default), 'off', 'low' or 'high', as render's `effects`. */
    readonly effects?: EffectState;
    /** The effect clock, { step, rand } each 0 to 5 (default { step: 0, rand: 0 }, the game's start). */
    readonly effectClock?: EffectClock;
    /** The time in ms since the epoch the clock is at, which says whether Live shows Low (an odd second); default 0. */
    readonly effectMs?: number;
}

/** One of the designer's suns: where it stands (design space, feet), its color (0 to 1), its attenuation and radius. */
export interface DesignerSun {
    readonly pos: Vec3;
    readonly colour: readonly [number, number, number];
    readonly attenuation: number;
    readonly radius: number;
}

/** The lights of the designer's edit view (editLights). */
export interface EditLights {
    readonly suns: readonly DesignerSun[];
    /** The ambient color, 0 to 1, given in full to a face turned toward the viewer, half edge on, none turned away. */
    readonly ambient: readonly [number, number, number];
}

/** One call's count of the PNGs it reads and the textures it generates, against MAX_IMAGE_PIXELS: see imageBudget. */
export interface ImageCallBudget {
    /** Counts a PNG by its header (each byte list once), refusing before it is decoded; bytes that aren't a PNG are left to the decoder. */
    png(png: Uint8Array): void;
    /**
     * Counts generateTexture(kind, opts) from its options (texturePixels), refusing before it is drawn; `name` is the
     * texture in a refusal ("requests[4].generate"). Returns the function that draws it, once, and counts its real size.
     */
    reserve<K extends TextureKind>(kind: K, opts: TextureOptions[K] | null | undefined, name: string): () => {
        png: Uint8Array;
        size: [number, number];
        tileFt: number;
        notes: string[];
    };
    /** The pixels counted so far. */
    readonly pixels: number;
}

/** The name of a screen layout: one of SCREEN_LAYOUTS. */
export type ScreenLayoutName = CoreScreenLayoutName;

/** A drawn screen's own shape: each corner's radius in pixels (0 is square), and its polygon in UVs, anticlockwise from the bottom left. */
export interface ScreenOutline {
    corners: {
        tl: number;
        tr: number;
        br: number;
        bl: number;
    };
    polygon: [number, number][];
}

/** What a plate needs of a drawn screen; renderScreen's result has it. */
export interface PlateScreen {
    readonly size: readonly [number, number];
    readonly outline: {
        readonly polygon: readonly (readonly [number, number])[];
    };
    readonly flat?: readonly [number, number] | null;
}

/**
 * Where a screen's plate goes: `at` is the middle of its back (the point on the wall or desk), `facing` the way it
 * faces, `up` the way its top points (by default as near +z as that allows), `widthFt` its width (its height follows
 * from the image; `heightFt` may differ from that by a twentieth), `thicknessFt` how far it stands out (0.04), `slot`
 * the palette slot holding the image, `glow` the front's self-illumination (1, as the game's own screens are drawn).
 */
export interface ScreenPlateOptions {
    readonly at: Vec3;
    readonly facing: Vec3;
    readonly up?: Vec3;
    readonly widthFt: number;
    readonly heightFt?: number;
    readonly thicknessFt?: number;
    readonly slot: number;
    readonly glow?: number;
}

/** A tiling image (PNG bytes) laid on the surface at world scale, `tileFt` feet across, tinted by `tint`. */
export interface AtlasMaterial {
    readonly image: Uint8Array;
    readonly tileFt: number;
    readonly tint?: readonly number[];
}

/**
 * A procedural material, drawn at each texel's world position so it stays crisp at any px per ft. 'hullPlating':
 * plates `panelFt` feet square (default 4) in shades of `tone`, seams, rivets and hatches, as generateTexture's.
 */
export interface AtlasPattern {
    readonly pattern: 'hullPlating';
    readonly panelFt?: number;
    readonly seed?: number;
    readonly tone?: readonly number[];
}

/**
 * A marking (PNG bytes) centred at `at`, its top toward `up`, facing out along `normal`, `sizeFt` [width, height] feet;
 * it lands on surfaces facing its way within `depthFt` (default 0.5) of `at` along the normal.
 */
export interface AtlasMark {
    readonly image: Uint8Array;
    readonly at: Vec3;
    readonly up: Vec3;
    readonly normal: Vec3;
    readonly sizeFt: readonly [number, number];
    readonly depthFt?: number;
}

/**
 * One texture for planPalette: its image (PNG bytes), whether it tiles, the faces that use it (UV selections or single
 * faces), the part of the image [u0, v0, u1, v1] they use now (the whole image by default; ignored for a tiling
 * texture, which takes its whole image), its depth ('auto', the default, keeps every colour; 1 or 8 quantise when
 * asked), `shareColours` (opt-in: the name of a group of images, several screens say: those whose pieces fit a sheet
 * together share one indexed sheet, quantised together to 256 colours if they hold more, and one that fits with no other
 * is left as it is; it frees slots, at the memory its note gives) and, opt-in only, a library texture id to use
 * instead.
 */
export type TextureRequest = DeepReadonly<Omit<CoreTextureRequest, 'image' | 'faces'>> & {
    readonly image: Uint8Array;
    readonly faces: readonly (UvSelection | FaceRef)[];
};

/** A palette slot in a plan: what it holds (planned, or kept), its depth (null for a library texture), size and memory. */
export type PlannedSlot = DeepReadonly<CorePlannedSlot>;

/** What hullVolume takes the least of, and its pick (see hullVolumeParts). */
export type HullVolumeParts = DeepReadonly<CoreHullVolumeParts>;

/** The off-grid offset Finalize uses: feet on each axis, and the hull volume it gains in m³, measured on the moved design. */
export type OffsetFound = DeepReadonly<CoreOffsetFound>;

/** What the offset search found and counted (see searchOffset). */
export type OffsetSearch = DeepReadonly<CoreOffsetSearch>;

/** A step of the finalize pass as it starts (see finalizeCopy). */
export type FinalizeStep = DeepReadonly<CoreFinalizeStep>;

/** What the finalize pass made, and whether Finalize may write it (see finalizeCopy). */
export type FinalizeResult = DeepReadonly<CoreFinalizeResult>;

/** The design's memory as the game counts it at Finalize, split up (see memoryBreakdown). */
export interface MemoryReport {
    /** The design's own fields, strings and palette array, without the images. */
    readonly design: number;
    /** The decoded palette images and the thumbnail. */
    readonly images: number;
    /** Every part Finalize keeps. */
    readonly parts: number;
    /** The spacecraft's own fields. */
    readonly spacecraft: number;
    /** The sum: the game's "bytes blueprint data" figure. */
    readonly total: number;
    /** The limit Finalize holds it to: 120,000,000 bytes. */
    readonly limit: number;
    /** `total` over `limit`. */
    readonly share: number;
    /** `parts` by part type, the most bytes first. */
    readonly byType: readonly {
        readonly type: number;
        readonly name: string;
        readonly parts: number;
        readonly bytes: number;
    }[];
    /** The game's compressed-size check, as passed in (memoryBreakdown never makes it); null when none was. */
    readonly compressed: CompressedSizeCheck | null;
}

/** A size rule of the game's blueprint v2 check: 'old', 'new' (the server's) or 'client' (see compressedSizeCheck). */
export type SizeRule = CoreSizeRule;

/** The game's compressed-size check, field by field (see compressedSizeCheck). */
export type CompressedSizeCheck = DeepReadonly<CoreCompressedSizeCheck>;

/** A side a reference drawing is drawn from: front (from ahead), back, left (from port, nose left), right (nose right), top (nose up). */
export type ReferenceView = CoreFitView;

/**
 * One reference drawing: its view and its PNG bytes, a solid shape on a plain background. `ftPerPx`, when given, is the
 * drawing's own scale (a reference plane's width over its picture's width in pixels), above 0: the drawing is scaled by
 * it, not by a stated size.
 */
export interface ReferenceImage {
    readonly view: ReferenceView;
    readonly png: Uint8Array;
    readonly ftPerPx?: number;
    /** The picture's center in the ship, for `byPlace`. */
    readonly origin?: Vec3;
}

/**
 * withCursor(companion, at): the companion with the 3D cursor at `at` (feet), for writing a document's companion with
 * its cursor. The same companion when the cursor is there already, and the same object again for the same companion
 * and the same three numbers. At the origin the companion keeps no cursor, so the file is written as before. A cursor
 * set drops a bad cursor value read from the file, which is otherwise written back as it was.
 */
export declare function withCursor(c: Companion, at: Vec3): Companion;

/**
 * The ship's size as chosen, which the drawings without a scale of their own are scaled to: `lengthFt` (side and top
 * drawings) and `beamFt` (front and back drawings need it); `heightFt` is only checked against the side and front drawings. Each 0.1 to 10,000 ft.
 * `parts` 'hull+mesh' counts Mesh parts in the design's outline as well as Hull parts; `only` takes these parts alone in its place. `byPlace` lays the ship on each
 * picture by its coordinates (every reference then needs `ftPerPx` and `origin`), not center on center. `background`: a pixel on the background of the one reference.
 * `contrast`: the color distance from the background that counts as ship, 1 to 441; 40 when left out.
 */
export interface ReferenceFitOptions {
    readonly lengthFt?: number;
    readonly beamFt?: number;
    readonly heightFt?: number;
    readonly parts?: 'hull' | 'hull+mesh';
    readonly only?: readonly number[];
    readonly byPlace?: boolean;
    readonly background?: readonly [number, number];
    readonly contrast?: number;
}

/** How a design fits its reference drawings (see fitToReference). */
export type ReferenceFit = DeepReadonly<CoreReferenceFit>;

/** One view of a ReferenceFit. */
export type ReferenceViewFit = DeepReadonly<CoreReferenceViewFit>;

/** A box: its least and greatest corner, in feet. */
export type Box = DeepReadonly<CoreBox>;

/** What measureDesign found (see measureDesign). */
export type MeasureFacts = DeepReadonly<CoreMeasureFacts>;

/**
 * readCompanion(text): the companion file's text as a companion: { companion, readable, warnings }. Never throws. A file
 * that isn't valid JSON, has no "drydock" version or one above 1, or has a field of the wrong shape gives the empty
 * companion, `readable: false` and one warning saying why; one bad entry in a readable file is left out with its own
 * warning and the rest is kept. Keys this version doesn't know are kept in `other`; an entry left out, and keys inside a
 * kept entry that this version doesn't know, are kept raw in the companion and written back unchanged (never applied or
 * checked for stale parts). JSON nested deeper than 64 levels is unreadable. The warnings don't name the file. A companion
 * with `readable: false` is the empty one, not the file's content: never write it over the file.
 */
export declare function readCompanion(text: string, o?: {
    readonly unsaved?: boolean;
} | null): {
    readonly companion: Companion;
    readonly readable: boolean;
    readonly warnings: readonly string[];
};

/** What a recovery copy can leave out of its companion: a part kept as read, or paint layers past what a copy holds. */
export type RecoveryLeftOut = CoreRecoveryLeftOut;

/** writeCompanion(companion, o?): the companion as the text of its file: keys sorted, two-space indent, a newline at the end, unknown keys and left-out entries written back. The same data gives the same text. The texture list's unsaved images go in only with `o.unsaved` (a save writes them as files); a recovery copy (`o.recovery`) also leaves out a texture list, placed props or a prop library kept as read because they couldn't be used, takes the pixels of the paint layers whose files `o.layers` names, and says what it left out in `o.warnings` and `o.leftOut`. With options, both `unsaved` and `recovery` are given. Never throws; JSON nested deeper than 64 levels is written as null. Never write a companion read with `readable: false` over the file: it is the empty one, and the file's content would be lost. */
export declare function writeCompanion(c: Companion, o?: {
    readonly unsaved: boolean;
    readonly recovery: boolean;
    readonly layers?: Iterable<string>;
    readonly warnings?: string[];
    readonly leftOut?: RecoveryLeftOut[];
} | null): string;

/**
 * The undoable Command a companion edit stands for, for the host's DesignDocument
 * (doc.apply(commandOfCompanionEdit(setPartName(81, 'Mast')))). The edit is checked and copied first, as commandOf
 * checks an edit: a malformed one throws a SohError naming the argument. The command leaves the design as it is and
 * changes the document's companion; it is refused when the edit names a part of the wrong kind (setStationSet a part that
 * isn't a room void, setStationSet one that isn't a station or console). Host only: a Command holds functions.
 */
export declare function commandOfCompanionEdit(e: CompanionEdit): Command;

/**
 * `cmd` with the companion edit `e` run after it, as one undoable Command under `cmd`'s label: a hand "Make symmetric
 * now" (the part rebuilt and its switch turned on) is one undo step, and a refusal of either leaves the design and the
 * companion as they were. The CheckHost's edit request and the tools' Session.edit both use it. `e` is checked as commandOfCompanionEdit checks it. Host only: a Command holds functions.
 */
export declare function commandWithCompanion(cmd: Command, e: CompanionEdit): Command;

/**
 * The design's host when its checks should run apart from the caller (in a worker, say): it holds one DesignDocument
 * with its companion and answers each HostRequest with one 'reply'. Every change (open, edit, companion edit, undo,
 * redo, amend) adds one to the version the reply gives. An amend replaces the last undo step (DesignDocument.amendLast)
 * and is taken only at lastStepVersion, the version of the last change that moved the history (a reference rename or a
 * cursor move doesn't; a step noted with noteChange does); at any other it is refused with AMEND_STALE. A change schedules one check through `schedule`; when it runs, a check
 * a later change has overtaken does nothing, so quick edits cost one check. An edit with check: false (a drag step)
 * schedules none and cancels the one pending, and the drag's last step asks for it. The check is allChecks with the
 * shape-notes flag (setShapeNotes), posted as a 'checks' event with its version, its delta against the result posted
 * before (against no problems after an open) and its time from `now`, then a 'timing' event. A refused request replies
 * ok: false with the core's message and changes nothing. A companion file read as unreadable is never written back:
 * save leaves companionText out, sets companionUnreadable and gives a warning, and companion edits are refused. A save
 * also gives companionTextOverExisting, for a companion file at the save's path other than the one the design's
 * companion was read from (CheckClient.save).
 *
 * A caller in the host's own thread (the app's Claude tools) reads the open DesignDocument from `document`, applies
 * its own commands to it (apply, undo, redo) and then calls noteChange(), which counts one version and schedules one
 * check, as an edit request does; `version` is the version now and `companionUnreadable` says the companion file was
 * read as unreadable at open. With options.check, the host runs no check itself: a check that comes due calls it with
 * { version, design, shapeNotes } (scheduled as before), and the answer comes back through checked(version, result,
 * ms), posted as 'checks' and 'timing', or checkFailed(version, error), posted as 'checksFailed'. checked takes any
 * version from the last one posted up to the version now, so a check held back may be sent later for the design as it
 * is then; a result older than the one posted, or for a document since replaced by an open, is dropped. Host only: it
 * is a class.
 */
export declare class CheckHost extends CheckHostBase {
    constructor(o: CheckHostOptions);
}

/**
 * The caller's side of a CheckHost, over a PortLike: each call posts a request and resolves with its reply, or rejects
 * with a SohError carrying the host's refusal. `version` is the newest version a reply gave and `latest` the newest check
 * result; `updating` is true while they differ, and onUpdating hears each flip. A result older than `latest` is dropped.
 * checksFor(version) waits for the first result for that version or a later one: a Claude call waits on its own edit.
 * save() gives companionText null when the companion file was read as unreadable (companionUnreadable is then true)
 * and must not be written over, or when no companion was given at open and it is still empty. The caller compares
 * resolved paths: it never writes over the file an unreadable companion was read from, even once fixed; over any other
 * companion file already at the save's path, readable or not and not a link, it writes companionTextOverExisting (the
 * empty companion when companionText is null) and tells the user the old companion file was replaced, since left
 * alone its entries would be applied to this design by part id at the next open. A check that throws is reported to
 * onChecksFailed and rejects the checksFor waiters for that version; the host stays usable. checksFor also rejects when the newest change was a
 * drag step (check: false), since no check is coming. When the port reports the host gone (PortLike.onClose), every
 * pending call and waiter rejects with its reason, later calls reject at once, and `updating` is false. undo() and
 * redo() give the version and the ChangeEvent, or null when there was nothing to take back or make again.
 * amend(version, label, edits, { companion }) makes the last step again with `edits` (and the companion edit, when
 * given) in its place, refused with AMEND_STALE when `version` (its own step's reply's) is no longer the version of the
 * last step on the history. edit and amend with no edits and a companion edit make that companion edit's own step,
 * with its notes, under `label` (Make Prop's panel).
 * noteVersion(v) is for a change the client made no request for (a step made on the host's own document, then noted
 * there with noteChange): it raises `version` to v when v is newer and updates `updating` as a reply does. Host only:
 * it is a class.
 */
export declare class CheckClient extends CheckClientBase {
}

/**
 * Where a host's checks run when they are handed out (CheckHostOptions.check), in a worker, say. It keeps a copy of
 * the design from the CheckJobs it is sent and handles each as it arrives, in order: 'load' replaces the copy with a
 * design's bytes, 'patch' applies one diffDesign step to it, and 'check' runs allChecks on it with the job's
 * shape-notes flag, timed with `now`, and posts one 'checked' answer with the job's id and version. A check that
 * throws answers ok: false with the message, and the copy stays. A check before any load answers ok: false, "no design
 * is loaded". A patch that doesn't fit posts 'mirrorLost' once, and every check answers ok: false until the next
 * load. Nothing it is sent makes it throw. Host only: it is a class.
 */
export declare class CheckServer extends CheckServerBase {
    constructor(o: CheckServerOptions);
}
