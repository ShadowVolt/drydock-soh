// SPDX-License-Identifier: MIT
// The api, which `@drydock-soh/core/api` stands for in every package (its tsconfig.json's paths, and its bundles' aliases). Scripts are given every value exported here but
// HOST_ONLY's, so what is new for hosts alone (ready, op, questions, drop) is in
// ../index.ts.
export * from './constants';
export * from './tables';
export * from './edits';
export * from './calls';
export * from './interior';
export { arrayRooms, duplicateRooms, linkedWith, netOfRoom, pullMade, pullMeans, pullRoom, roomGrab, roomToBody, unlinkRooms } from './hands';
export type * from './types/hands';
export { belongings, carriedBy, groupParts, groupRooms, linesOn, setGroup, ungroup, volumeParts } from './groups';
export type { Belonging, Belongings, CarriedBy, GroupPatch, LineFaces, SharedLines } from './groups';
export type { ModPackRef, PartGroup } from './types/companion';
export type { LayerMask, MaskHow, MaskNoise, MaskRule, ShapeMask } from './types/companion/surface-paint';
export type { FaceOwn as FaceMark } from './types/companion/surface-uv';
export { setTrimSheet, mapToStrip, snapToStrip, setTrimBands, refitStrip, mapToBest, mirrorTwin, addScreen, setScreenStyle, setDesignColors, addMark, setMark, placeDecal, copyToDecal, makeLens, addPanelLines, editPanelLines } from './sheets';
export { bestStrips, flatAreas, fontFiles, layerStamp, markSpot, placementOf, previewPanelLines, proposeTrim, renderTexture, shipOutline, stripRun, stripsOfFaces, tooTall, trimOf, trimUse } from './sheets';
export type { BestOptions, BestStrips, FaceKind, OnStrips, PlaceUse, Placement, StripLay, StripScale, TooTall, TrimBandsInput, TrimInfo, TrimProposal, TrimStripInfo, TrimUse } from './sheets';
export type { TrimBand, TrimBands, TrimBox } from './types/companion/surface-trim';
export type { DecalWhere, FontFile, LineInput, LineLook, LinesPatch, LinesPreview, MapStripOptions, MarkPatch, MarkSpec, MarkSpot, NewScreen, RenderTextureOptions, StripInput, TrimSheetInput } from './sheets';
export type { FontName, LineNetwork, MarkEntry, OwnScreenStyle, PxRect, ScreenRecipe, SheetFrom, ShipOutline, StripPicture, TextRecipe, TrimLine, TrimPattern, TrimRecipe, TrimStrip } from './types/companion/surface-sheets';
export { gearDefaults, gearHinge, gearInfo, gearOutRefusal, gearPose, gearProblems, makeGear, mirrorGear, putBackGear, setGearMotion, setGearStep, takeOutGear } from './gear';
export type { GearDefaults, GearHinge, GearInfo, GearPieceSpec, GearPlane, GearPose, GearSize, GearSpec, GearState, GearStateOf } from './gear';
export { changedTurretPoints, clearTurretFrames, makeTurret, setTurretGunner, setTurretPoints, sweepPose, takeOutTurretPiece, turretDefaults, turretInfo, turretPose, turretSweep, turretSweepSteps, useAsTurretPiece } from './turret';
export type { MakeTurretOptions, ShipWay, TurretDefaults, TurretFacts, TurretGunnerChange, TurretInfo, TurretPointsChange, TurretPoints, TurretPose, TurretPosture, TurretShape, TurretSweep } from './turret';
export { addForm, drawingOf, formFaces, formState, redraw, setBothSides, setForm, setStandsOn, standsOn } from './forms';
export type { DrawingOf, NewFormOptions, StandsOnForm } from './forms';
export { addBody, bodyAfter, bodyFaces, bodyLoop, bodyReading, bodyView, cutShape, cutsOf, setAreas, setBody, setCutter, setLines, setPoints, shapeBody } from './bodies';
export type { AreaWay, BodyArgs, BodyFaces, BodyKind, BodyReading, BodyView, CutRow, LineWay, NewBodyOptions } from './bodies';
export type { BodyArea, BodyDrawing, BodyLine, BodyPoint, BodyPrimitive, BodyShape, BodyStep, Drawing, Drawings, FormDrawing, FormHole, FormSection, FormShape, FormStep, HoleMode, PlacesOn, PrimitiveKind } from './types/companion/drawings';
export type { Folding, FoldingPiece, GearHow, GearMove, GearOut } from './types/companion/folding';
export { DesignDocument, commandOf, commandOfCompanionEdit, commandOfEdits, commandWithCompanion, commitSheets, settleHullVolume } from './document';
export { CheckClient, CheckHost, CheckServer, PointLookup } from './host';
export type {
  AddTextureOptions, AddTextureSource, AddWindowOptions, Allocation, ApplySource, ApplyTextureOptions, ArgKind, ArraySpec, AtlasMark, AtlasMarkSpec,
  AtlasMaterial, AtlasMaterialSpec, AtlasOptions, AtlasPattern, AtlasPlan, AutoDensity, BevelOptions, BoardingRampSpec, BooleanMode, BooleanOptions,
  BooleanResult, Box, BridgeEnd, BridgeEndFaces, BridgeOptions, CachedDoorRecord, CachedProp, CanopyStyle, CeilingPlane, ChangeEvent, ChangePartTypeOptions, CheckAnswer, CheckDelta,
  CheckHostOptions, CheckJob, CheckResult, CheckServerOptions, Colour, CombatValues, CommittedSheets, Companion, CompanionEdit, CompanionOp, CompressedSizeCheck, ConformOptions, ConvertToFormOptions, CreaseEdge,
  CrewDoor, CrewJob, CrewRoles, CrewRow, CrewSpot, CrewSpotKind, CustomView, CutOptions, CutterSpec, DecimatePartsOptions, Decimated,
  DeepReadonly, DeformRange, DeformSpec, Deformed, DensityRole, Design, DesignFields, DesignModuleSlot, DesignPatch,
  DesignPropertiesPatch, DesignState, DesignerFaces, DesignerSun, DoorAddedPart, DoorAt, DoorBetweenOptions, DoorDefaults, DoorInfo, DoorMotion, DoorOptions,
  DoorRecord, DoorSide, EdgeRef, EdgeSelector, Edit, EditDoc, EditLights, EditOp, EditParam, EditResult, EffectClock, EffectState, ExportedFaces, Falloff, FalloffShape, ExportOptions, ExtractFaceToPartOptions, Face,
  FaceAttributes, FaceAttributesPatch, FaceColour, FaceColourOptions, FaceFigures, FaceRef, FaceSelector, FaceTexture, FacesAsShapes, FacesWhere, Fade,
  FilletOptions, FinalizeResult, FinalizeStep, FinishPatch, FitReport, FontOption, Frame, GuideSource, GuideStep, HandProjection, HeldPaint, HostEvent,
  HostRequest, HullPartOptions, HullVolumeParts, IconParts, ImageCallBudget, ImageCompressor, ImagePreview, ImportOptions, ImportReport, InsetOptions, Island,
  IslandPackReport, KitPiece, KitPlacement, KnifeCut, KnifeLine, LaidLayer, LayerBytes, LayerPatch, LayerToSave, LayerTrouble, LeafFrame, LibraryInput, LibraryRef, MaskAsIf,
  LibraryTextureImage, LibraryTextureRule, LiftSpec, LiftStop, LiftStopSpec, LinkGroup, LiveSymmetry, LookName, LoopCutOptions, MakeDoorOptions, MakeWindowOptions, Mat4,
  MeasureFacts, MemoryReport, MergeAt, MergeFlatOptions, MergedFlat, MeshElements, MeshFormat, MeshTopology, MirrorPlane, MisplacedLayers, ModuleInfo, ModuleSlot, ModuleSystemName,
  DrawColor, DrawMask, DrawnFrom, DrawnPicture, DrawStep, MoveElementsOptions, NewLayer, NewPartOptions, NewPartType, NoteWarning, OffsetFound, OffsetSearch, OperatorPlace, OutsideHow, OutsideResult, OwnPicture,
  OwnTextureImage, OwnedJob, OwnedPart, OwnedState, PackIslandsOptions, PackOptions, PackPlan, PaintLayer, PaintStack, PaletteReport, PaletteSlot, RoomOffer, RoomOffers, ParamSchema,
  Part, PartFamily, PartGeometry, PartKind, PartModule, PartOverride, PartReference, PathBlock, PathGraph, PathNetwork, PendingSeam, PictureOptions, PixelDelta, PlacedPart,
  PlacedProp, PlacedProps, PlacedRooms, PlacingCost, Plane, PlannedSlot, PlateScreen, PlateSpec, PlatesOptions, PortLike, ProbeEnd, Problem, ProfileBend, ProfileSpec,
  ProjectMode, PropDef, PropLibrary, PropListing, PropPartType, PropPlacement, PropRole, PropStatus, PropTarget, PushPullOptions, Raster, Rebalanced,
  RecoveryLeftOut, ReferenceFit, ReferenceFitOptions, ReferenceImage, ReferencePlane, ReferenceView, ReferenceViewFit, RenderOptions, ReportLine, ReportSection,
  Rgb, RoomLink, RoomOptions, RoomRecord, RoomSpec, RoomsEntry, Route, RouteExplanation, RouteFailure, RouteLeg, RouteLegKind, SavedProbe, ScreenLayoutName,
  ScreenOptions, ScreenOutline, ScreenPlateOptions, SeamEdge, SectionLoftSpec, SeparateHow, SetCanopyWindowOptions, SettingSpec, SettingValue, ShapeName, SheetNotes,
  ShellOptions, Shelled, ShipReport, SightOptions, SightReport, SimilarBy, SizeRule, Sketch, SliceOptions, Sliced, SlideOptions, SlotRow, SlotSource, StackDrawer, StaleEntry,
  StationSet, StationSetChange, StoredStates, StripSpec, SubdivideOptions, Suggestion, SurfaceEntry, SurfaceHit, SurfaceRay, SurfaceSources, SurfaceTexture, Symmetrized, SymmetryLink,
  SymmetrySpec, SystemName, SystemsEntry, TextureKind, TextureOptions, TextureRequest, TextureSource, ThemeColors, TieOptions, TroubledLayers, TurretPiece,
  UnwrapMethod, UnwrapOptions, UvCornerRef, UvEdge, UvLayer, UvPin, UvReport, UvSelection, UvTarget, UvTransform, Vec2, Vec3, ViewCone, ViewConeOptions, ViewName,
  VoidKind, VolumeKey, WedgeSlope, WindowAt, WindowIn, WindscreenAt, WrapHullOptions,
} from './types/api';
export type { Corner, FitOptions, Gap, GapReason, GravityArea, GravityDown, Leg, LightArea, LinkEnd, Piece, Run, RunSection, RunShape, Space } from './types/api';
export type * from './types/interior';
export type { GravityHeight, PlatformMark } from './types/companion/rooms';
export type { IgnoredCause, ProblemCause, ProblemCauses } from './types/api';
export type { IgnoreMark } from './types/companion';
export type { CauseTopic, Weight as ProblemWeight } from './types/checks/problem';
export type { Alert, DoorButtons, EngineStreaks, GameMesh, GameModels, GamePicture, GamePixels, GameScreens, ModelKind, PlacedModel, ShieldBubble, ShipState, ShownEffect } from './types/api';
export type { Beacon, LampSprite, LightSprite, ShipLamp, ShipLamps, ShipLight, ShipLook, ShipPicture } from './types/api';
