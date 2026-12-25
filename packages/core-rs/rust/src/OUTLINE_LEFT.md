# What the outline leaves out

## Has its home elsewhere
| In the TypeScript core | Now |
|---|---|
| `build/cdt.ts P2` | Vec2 and [u32; 3] |
| `build/cdt.ts Tri3` | Vec2 and [u32; 3] |
| `build/doorway.ts DoorSide` | a type of companion/types.rs or vec3.rs |
| `build/door-motion.ts DoorMotion` | a type of companion/types.rs or vec3.rs |
| `build/hull/bevel/common.ts unit` | vec3.rs unit_recip_hypot or unit_recip, by the `len` it takes |
| `build/hull/bevel/common.ts mid` | vec3.rs mid |
| `build/hull/bevel/common.ts sameAttr` | vec3.rs same_bytes |
| `build/hull/edits.ts EditCommand` | its triangles are counted by the budget as the op is made |
| `build/hull/kernel.ts newell` | vec3.rs newell |
| `build/hull/overlay-follow.ts HULL_SHAPE_OPS` | the op table says it of each op (Kinds) |
| `build/hull/overlay-follow.ts NO_HULL_SHAPE_OPS` | the op table says it of each op (Kinds) |
| `build/hull/overlay-follow.ts noScale` | model/commands.rs no_scale |
| `build/hull/slice.ts FaceAttributesPatch` | one with model/commands.rs AttrPatch |
| `build/hull/welded-view.ts weldedViewStats` | counts builds for a TypeScript test |
| `build/kit.ts Bounds` | a shape that has one home (vec3 Bounds or Segment, model/commands FaceRef, companion MeshRef) |
| `build/rooms.ts mergeChanges` | model/change.rs merge_changes |
| `build/shapes.ts Vec2` | a type of companion/types.rs or vec3.rs |
| `build/shapes.ts Axis` | a type of companion/types.rs or vec3.rs |
| `checks/calc.ts entriesByPartId` | ByPart is walked by part id already |
| `checks/diagnostics-collision.ts ShellGap` | a shape that has one home (vec3 Bounds or Segment, model/commands FaceRef, companion MeshRef) |
| `checks/report.ts Box` | a shape that has one home (vec3 Bounds or Segment, model/commands FaceRef, companion MeshRef) |
| `companion/hidden-faces.ts HiddenFaces` | one with a type of companion/types.rs, or a bit of the op table |
| `companion/index.ts EMPTY_COMPANION` | companion/types.rs empty_companion |
| `companion/index.ts isCompanion` | a Companion is one by its type; what a caller gives goes through read_companion |
| `companion/index.ts CompanionOp` | the CompanionEdit enum in companion/index.rs and the op table hold it |
| `companion/index.ts COMPANION_OP_KEYS` | the CompanionEdit enum in companion/index.rs and the op table hold it |
| `companion/index.ts COMPANION_OPS` | the CompanionEdit enum in companion/index.rs and the op table hold it |
| `companion/index.ts applyCompanionEdit` | the CompanionEdit enum in companion/index.rs and the op table hold it |
| `companion/index.ts companionEditNotes` | the CompanionEdit enum in companion/index.rs and the op table hold it |
| `companion/index.ts companionEditLabel` | the CompanionEdit enum in companion/index.rs and the op table hold it |
| `companion/links.ts Links` | one with a type of companion/types.rs, or a bit of the op table |
| `companion/links.ts unlinkParts` | companion/drop.rs unlink_parts |
| `companion/links.ts WHOLE_MOVE_OPS` | one with a type of companion/types.rs, or a bit of the op table |
| `companion/new-part-type.ts NewPartTypeEdit` | model/edit.rs Edit, and the CompanionEdit enum |
| `companion/placed-props.ts CachedDoorMade` | one with a type of companion/types.rs, or a bit of the op table |
| `companion/placed-props.ts CachedDoorRecord` | one with a type of companion/types.rs, or a bit of the op table |
| `companion/placed-props.ts dropPlacedParts` | companion/drop.rs drop_placed_parts |
| `companion/placed-props.ts withPlacedProps` | companion/placed_props.rs with_placed_props |
| `companion/prop-library.ts dropPropParts` | companion/drop.rs drop_prop_parts |
| `companion/rooms.ts Dome` | one with a type of companion/types.rs, or a bit of the op table |
| `companion/rooms.ts Box` | a shape that has one home (vec3 Bounds or Segment, model/commands FaceRef, companion MeshRef) |
| `companion/rooms.ts roomPartIds` | companion/drop.rs room_part_ids |
| `companion/rooms.ts linkPartIds` | companion/drop.rs link_part_ids |
| `companion/rooms.ts dropRoomParts` | companion/drop.rs drop_room_parts |
| `companion/sketches.ts Vec2` | one with a type of companion/types.rs, or a bit of the op table |
| `companion/surface-paint.ts LAYER_KINDS` | the variants of LayerKind and Blend |
| `companion/surface-paint.ts BLENDS` | the variants of LayerKind and Blend |
| `companion/systems.ts SystemsEdit` | model/edit.rs Edit, and the CompanionEdit enum |
| `geometry/movement.ts Box` | a shape that has one home (vec3 Bounds or Segment, model/commands FaceRef, companion MeshRef) |
| `geometry/obstruction.ts isOmitted` | model/index.rs is_omitted |
| `geometry/obstruction.ts sameParts` | PartList::same, and the index's change numbers |
| `geometry/rasterise.ts unit` | vec3.rs unit_div_or_x |
| `geometry/recent.ts RecentCache` | a cache by object: a memo on the design, list, mesh or shape it is about, or js Keyed there |
| `geometry/silhouette.ts M4` | model/mat4.rs Mat4 |
| `geometry/state.ts DesignState` | companion/types.rs has it |
| `geometry/state.ts DOOR_CLOSED` | model/state_parts.rs has it |
| `geometry/state.ts DOOR_OPEN` | model/state_parts.rs has it |
| `geometry/state.ts GEAR_EXTENDED` | model/state_parts.rs has it |
| `geometry/state.ts GEAR_RETRACTED` | model/state_parts.rs has it |
| `geometry/walls.ts Box` | a shape that has one home (vec3 Bounds or Segment, model/commands FaceRef, companion MeshRef) |
| `geometry/walls.ts boxOf` | vec3.rs box_of |
| `geometry/walls.ts freezeVec` | nothing in Rust can change a point that is only read |
| `texture/image.ts Vec2` | vec3.rs Vec2 |
| `texture/screens/draw.ts FontRef` | texture/font.rs FontChoice, which a style never sets to the pixel font |
| `texture/screens/draw.ts ScreenFiller` | ScreenStyle::filler |
| `texture/screens/draw.ts checkStyle` | a style is one by its type |
| `texture/uv.ts Vec2` | vec3.rs Vec2 |
| `model/commands.ts OperatorPlaceContext` | its two callbacks are parameters of set_operator_place |

## Exported, but no other module and nothing of the api calls it
Its writer ports it as a private helper, or `pub` when the harness compares it by name.

- `build/cdt.ts`: MAX_CDT_POINTS
- `build/crew-spots.ts`: gravityUpAt
- `build/deck-frames.ts`: pathLength, pathAt, nearestOnPath
- `build/doors.ts`: doorTooNarrow, doorTooLow
- `build/doorway.ts`: voidAhead, topAbove, SIDE_REACH_FT, SWITCH_OFF_FACE_FT
- `build/door-builder.ts`: DOOR_NORMAL_STALE_NOTE, DOOR_ALONG_STALE_NOTE, doorSidesSwappedNote, doorSidesSwappedRefusal
- `build/finalize.ts`: __searchKept, volumeSearchSteps, passedOverBy, offsetWords
- `build/fit.ts`: hullSkinWinding, insideHullSkin
- `build/hull/array.ts`: checkBudget
- `build/hull/bevel/common.ts`: MAX_BEVEL_SEGMENTS
- `build/hull/bevel.ts`: bevelMesh
- `build/hull/bridge.ts`: bridgeRail
- `build/hull/contacts.ts`: MAX_CUT_PAIRS
- `build/hull/decimate.ts`: MAX_TURN_DEG, FEATURE_WEIGHT, LINE_TOLERANCE_FT, NORMAL_SPLIT_DEG, decimateMesh, DEFAULT_MAX_ERROR_FT
- `build/hull/deform.ts`: deformWork
- `build/hull/extrude-edges.ts`: extrudeOffset
- `build/hull/fillet.ts`: fitNormals
- `build/hull/fillet-trim.ts`: TIP_MOVE_SHARE
- `build/hull/frames.ts`: MAX_SWEEP_PAIRS, DEFAULT_MAX_MITRE
- `build/hull/join.ts`: JOINED_INTO_HULL_NOTE, JOINED_INTO_MESH_NOTE
- `build/hull/live-plane.ts`: keptSide, planeAt
- `build/hull/loop-cut.ts`: MAX_LOOP_CUTS, loopFractions
- `build/hull/overlay-follow.ts`: RESEAT_REACH_FT, attachOverlays
- `build/hull/plates.ts`: shellFault
- `build/hull/plate-patch.ts`: MATCH_FT
- `build/hull/regions.ts`: NEEDLE_DEG, minAngleDeg, SAME_FIELD, NORMAL_BEND, fieldCorner, cornersOf, neighbours, widest
- `build/hull/slice.ts`: cutAlongPlane
- `build/hull/subdivide.ts`: MAX_SUBDIVIDE_LEVELS, subdivideWork, subdivideMesh
- `build/hull/surface-walk.ts`: normalAt
- `build/hull/symmetry.ts`: metric
- `build/hull/welded-view.ts`: WELDED_VIEWS_KEPT
- `build/hull-suggestions.ts`: MAX_SUGGESTIONS, MIN_SUGGESTION_SHARE, MAX_CELLS_PER_SIDE, BOX_FACE_PAST_M, suggestionId, triangleTouchesBox, largestRectangle, largestBox, boxPart, hullSuggestions
- `build/lifts.ts`: MAX_LIFT_STOPS
- `build/offset-search.ts`: MAX_OFFSET_COUNTS, OFFSETS_MEASURED, OFFSET_FLOOR_FT, axisCandidates, movedBy, shiftProblems, COUNTS_PER_STEP, TOP_PER_AXIS, axisBatches
- `build/paths.ts`: MAX_ROOM_NODES, roomWalkPaths
- `build/place-props.ts`: PLACE_PROP_WHAT, PROPS_INTO_LIBRARY, notALibraryRefusal, noSuchPropRefusal, propRoomKeptNote, propSidesKeptNote, propTieNeededNote, propNoVolumeNote, propNotCountingNote, NO_PROPS_TO_PLACE, propPlacedAsReadNote, VIEW_BITS, DOOR_RECORD_NEAR
- `build/prop-overrides.ts`: REVERT_WHAT, NOTHING_TO_REVERT, notInLinkedPropRefusal, noPlacedPropRefusal, DUPLICATE_PLACED_WHAT, propPartsBackNote, propHelpersKeptNote
- `build/prop-part-types.ts`: withDoorHelpers, partsListText, propHelpersNote
- `build/prop-status.ts`: noLibraryRefRefusal, PROP_STATUS_WHAT
- `build/prop-update.ts`: UPDATE_PROPS_WHAT, propUpdatedNote, propPartsAddedNote, propPartsRemovedNote, propPartsKeptPlainNote, propPaintKeptNote, propShapeKeptNote, propBothKeptNote, propShapeHeldNote, propPaintHeldNote, propSkippedNote, propLockedUpdatedNote, propNotInLibraryNote, propOtherLibraryNote
- `build/ramp.ts`: RAMP, planBoardingRamp
- `build/repairs.ts`: FOLD_CHECKS, checkFolds
- `build/room-owned.ts`: writtenOf, matchesWritten, settingsText, sameSettings, looksOf, sameLooks, ownerOf, rebuildOwned
- `build/scale.ts`: scaledAllocations
- `build/windows.ts`: WINDOW_OPACITY, GLASS_COLOUR, openingSlack
- `checks/blueprint-v2.ts`: BP_V2_HEADER_SIZE, SERVER_ZSTD_VERSION, SIZE_LEVEL_ZSTD, ESTIMATE_LEVEL_ZSTD, compressBound, sizePercent, applyClientMargin, judgeSize
- `checks/calc.ts`: HULL_VOLUME_VALUES, solarArrayOutput
- `checks/crew-reach.ts`: STATION_REACH_FT, SPAWN_RISE_FT, gameUnit, levelStationFrame, consoleFrame, stationDistance2D2, closeEnoughToSit
- `checks/data.ts`: QUALITY_BOOST_F, DENSITY_OF_METAL_HULL, NAME_FORBIDDEN_CHARS, STREAMLINE, HULL_DENSITY_FACTOR, HULL_DENSITY
- `checks/delta.ts`: NUDGE_FT
- `checks/diagnostics-collision.ts`: SAMPLE_CAP, label, shellGaps, voidShape
- `checks/diagnostics-door-motion.ts`: DOOR_NARROW_SLACK_FT, DOOR_NARROW_FIX
- `checks/diagnostics-pathing.ts`: PATHING_DIAGNOSTIC_IDS
- `checks/diagnostics-play.ts`: PLAY_DIAGNOSTIC_IDS, HOLD_HOLD, WARP_CYCLE_S, WORST_SKEW_OUTPUT, warpFiring, warpRecharge, turretViewAgainstBase
- `checks/diagnostics-ramp.ts`: GROUND_TOLERANCE_FT, rampFrame, rampWalkIns, rampAirSteps, SIDE_STEP_FT, SIDE_MIN_STEP_FT, SIDE_HITCH_FT, rampSideSteps, inBox, hullAt, __rampCache
- `checks/diagnostics-shape.ts`: SHAPE_DIAGNOSTIC_IDS, T_JUNCTION_TOL_FT, TRI_FACE_BYTES, triangleBudget
- `checks/display.ts`: displayCalculated
- `checks/fight.ts`: damageDice, resolveHit, stopsShots, hitChance, shieldSecond, shieldSeconds, bayVolley, attackerOf, targetOf, FIGHT_CHECKED, estimateFight
- `checks/geometry-checks.ts`: partVertexLocs, qtDoubleL
- `checks/index.ts`: SERVER_ONLY_CHECKS
- `checks/memory.ts`: SIZEOF_AUSCTRI, SIZEOF_AUSCTRIPACK, SIZEOF_AUSCQUADPACK, SIZEOF_AUSCCORNEREXTRA, FACE_FIELDS, qvectorAppendCapacity, qimageBytesPerLine, recalcNormal, triPackBytes, quadPackBytes, faceMemoryUsage
- `checks/operators.ts`: EYE_FT, OPERATOR_NOTE_IDS
- `checks/report.ts`: countFaceTriangles
- `checks/rounds.ts`: ROUNDS
- `checks/textures.ts`: TEXTURE_DIAGNOSTIC_IDS
- `checks/triangle-budget.ts`: overBudgetAt
- `checks/turret-fire.ts`: muzzleAt, turretFacts, shotAt, aimAt, sweepPose, buildSilhouettes, sweepTurret
- `companion/layer-copy.ts`: LAYER_COPY_BYTES
- `companion/links.ts`: sameFaces
- `companion/new-part-type.ts`: isNewPartType, setNewPartType
- `companion/part-names.ts`: trimmedPartName
- `companion/placed-props.ts`: libraryPathsMeetRefusal, PLACED_PROPS_KEPT, placedPropProblem, RELOCATE_WHAT, otherLibraryRefusal, MAKE_LOCAL_WHAT, propMadeLocalNote, propMadeLocalForPartNote, notPlacedRefusal
- `companion/prop-library.ts`: PROP_NAME_MAX, NOT_A_LIBRARY, PROP_NAME_EMPTY, PROP_NO_PARTS, propNameTakenRefusal, partInPropRefusal, noPropRefusal, propJoinedNote, propLeftNote, propDefProblem, libraryProblem
- `companion/rooms.ts`: EMPTY_ROOMS, DEFAULT_TURN_DEG, turnDegOf, SPLIT_LEVEL_FT, isRigid, roomProblem, roomLinkProblem, sectionProblem, deckProblem, writeRooms, withNewRoom, withNewLink, withNewSection, withNewDeck, canonicalLoop, looksScaled
- `companion/sketches.ts`: MAX_SKETCH_STROKES, MAX_STROKE_POINTS
- `companion/surface.ts`: HULL_MATERIAL_NAME, PAST_UNIT_SQUARE, surfaceTextureProblem, UNSAVED_READ_EACH, UNSAVED_READ_TOTAL
- `companion/surface-paint.ts`: layerColorProblem
- `companion/surface-uv-follow.ts`: rigidMap
- `companion/systems.ts`: isQuality, systemsEntryProblem, setQuality
- `fit/outline.ts`: MAX_MASK_PIXELS, MASK_THRESHOLD, KEEP_PIECE_DIVISOR, fillTriangle
- `fit/reference.ts`: OUTLINE_FILL, SMALL_PIECE_SHARE, FIT_MAX_SIDE_PX, mirrorMask, fitResolution, fitView, fitWarnings
- `geometry/coplanar.ts`: COPLANAR_GAP_FT, COPLANAR_COS, COPLANAR_MIN_AREA_FT2, coplanarPairs
- `geometry/ground.ts`: lowestHullPoint
- `geometry/normals.ts`: edgeJoinWork, FAN_CUT_WORK
- `geometry/obstruction.ts`: BUILD_ZONE_HEIGHT_FT, __obstructionStats, isInsideObstructionModel
- `geometry/png.ts`: PNG_DECODE_LIMIT_BYTES
- `geometry/png-encode.ts`: crc32
- `geometry/rasterise.ts`: faceCollapsed, triContainsFuzzy, paintTriangles, ownHullSilhouette
- `geometry/rays.ts`: findNearestFaceLinear, sightFaces
- `geometry/ray-index.ts`: firstHitsPlain
- `geometry/sightable.ts`: STOPS_SHOTS
- `geometry/voids.ts`: HULL_VOID_KINDS, weldedEdgeUses
- `geometry/volume.ts`: silhouetteVolume, __volumeStats, __gridHoldersAlive, __gridHoldersFilled, releaseGridPieces, __gridPiecesHeld, __gridsAt, __voxelBits, __countGrids
- `geometry/walls.ts`: ON_WALL_FT, ROOM_MIN_VOLUME_FT3, ROOM_MATCH_MIN, WALL_REACH_FT, boxVolume, shellWinding, roomShells, skinDistance, skinSegmentHits, skinRayHit, WALL_MIN_SHARE, ENCLOSED_SHARE, MESH_MIN_SHARE, meshWallCrossing, inWalledVoid
- `import/gltf.ts`: MAX_NODE_DEPTH
- `import/index.ts`: MAX_PARTS, OVER_LIMIT_BYTES, orient
- `import/raw.ts`: isBlank, MAX_CLIPPED
- `knowledge/images.ts`: IMAGE_LIMITS
- `knowledge/textures.ts`: LIBRARY_TEXTURE_NAMES, EFFECT_CAPACITOR, SURFACE_EFFECT_COUNT
- `model/symmetry-follow.ts`: followPlane, followSymmetry, followHiddenFaces
- `render/cameras.ts`: FIT_MARGIN
- `render/effect-clock.ts`: effectStep, oddSecond, BD_AERIAL_PLATFORM
- `render/face-colours.ts`: litFactor
- `render/game-draw.ts`: SPRITE_WINDOW_FOCAL, polygonOffset, spriteSize
- `render/icon-parts.ts`: ICON_BADGE, spotCommodityIcon, composeBadge
- `render/index.ts`: drawnTriangles
- `render/labels.ts`: MIN_LABEL_SIZE, fitText
- `render/library.ts`: useTextureLibrary, findTextureLibrary, useBundledIcons, useBundledTextures, useBundledPictures
- `render/lighting.ts`: DESIGNER_SUNS, EDIT_AMBIENT, PREVIEW_AMBIENT, INSPECTION_FLOOR
- `render/own-textures.ts`: nameTexture, missing
- `render/sampler.ts`: mipLevels, libraryImage, libraryTexture, smoothEnlarge, hullPlateId
- `render/scene.ts`: stateFaces, shownDoorState, shownGearState, lockedDoorState, shipLight
- `render/sight.ts`: SEE_THROUGH_MAX, hit, pointsOn
- `texture/atlas-sheet.ts`: PICTURE_COPY_SHARE, NO_PIXELS, emptiedBy, reductionFigures, slotBytes, limitNotes
- `texture/auto-density.ts`: autoDensityFrom, existingDensity
- `texture/charts.ts`: ZERO_AREA_SQFT, FLAT_MAX_STRETCH
- `texture/continue-uv.ts`: continueUV, MADE_OFF_FT
- `texture/decal.ts`: DECAL_OFFSET_FT, DECAL_OFFSET_RANGE_FT, MARKING_OPACITY, MARK_MARGIN_FT
- `texture/density.ts`: texelDensity
- `texture/edges-uv.ts`: edgeSegments, gameEdgesUV, gameHorizontalUV, gameVerticalUV
- `texture/finish.ts`: CORNER_AT_FT, DIM_OWN_GLOW
- `texture/font.ts`: parseFont, rasteriseGlyph, BUNDLED_FONTS, bundledFontBytes, FONT_REFUSAL
- `texture/game-projections.ts`: MODES
- `texture/generators.ts`: PLAIN_DILATE_TAPS, dilate, decalSheet
- `texture/image.ts`: RESIZE_SOURCE_LIMIT_PX, RESIZE_LIMIT_MAX_PX, pngPixels
- `texture/islands.ts`: SAME_UV, hasEffect, islandsSteps, islandId
- `texture/look.ts`: sampleOwn
- `texture/lscm.ts`: RELAX_MAX_STEPS, RELAX_SETTLED, RELAX_MIN_WEIGHT, localOf
- `texture/materials/index.ts`: hash3, RIVET_FT, RIVET_PITCH_FT, aztecLayout, AZTEC_SCALES, MATERIAL_PATTERNS
- `texture/pack-islands.ts`: smallGutter, freeAfterPinned, fromPx, PICTURE_NEVER_TILED, stackedGroups
- `texture/paint/files.ts`: MAX_LAYER_PIXELS
- `texture/paint/flatten.ts`: ownersOf, blended
- `texture/paint/outside.ts`: takeLayerFile
- `texture/paint/raster.ts`: withTiles
- `texture/paint/reduce.ts`: isTwoColors
- `texture/paint/stack.ts`: layerPixels, checkColors, nextLayerId
- `texture/paint/stamp.ts`: hashOfRaster
- `texture/planner.ts`: PLANNER_CLEAN_MIP, sheetGutter, farSide
- `texture/presets/starfleet.ts`: aztecPlating, aztecPlatingMaterial, smoothHullPlating, lcarsPanel, windowRow, nacelleGrille, bussardGlow, deflectorGlow, escapePodHatch, registry, deckLabel, warningSign, deckPlating, wallPanels
- `texture/preview.ts`: isTwoTone, PREVIEW_DITHER
- `texture/project-hand.ts`: gridOf, handFrame
- `texture/render-uv.ts`: UV_ISLAND_EDGE, UV_FACE_EDGE, UV_PIN, UV_CHECKER
- `texture/report.ts`: UV_RANGE_LIMIT
- `texture/screens/draw.ts`: DISPLAY_PX_PER_RADIAN
- `texture/screens/layouts.ts`: renderScreenTraced
- `texture/screens/styles/lcars.ts`: LCARS_PALETTES
- `texture/screens/styles/plain.ts`: PLAIN_PALETTES
- `texture/seams.ts`: SEAM_OFFSET, SEAM_SCALE, textureSeams
- `texture/slots.ts`: sourceUses, changedUses, comparedUses, redrawSource
- `texture/strips.ts`: STRIP_BEND_DEG, stripBend
- `texture/strip-uv.ts`: stripLayout
- `texture/surface-state.ts`: withSlotAndUVs
- `texture/textures.ts`: facingByMesh, layByMesh
- `texture/tjoin.ts`: T_MIN_FT
- `texture/uv.ts`: shownIndexHeld
- `texture/uv-edits.ts`: pickedCorners, uvsOf, withEffectUVs, changesOf, keepLooks
- `texture/uv-map.ts`: MAP_MIN_THIN
- `texture/visibility.ts`: SWEEP_PX, SWEEP_DIRECTIONS, seenFrom
- `texture/wrap.ts`: easeJoins
- `model/commands.ts`: GLOW_MIN, listSlotWritten
