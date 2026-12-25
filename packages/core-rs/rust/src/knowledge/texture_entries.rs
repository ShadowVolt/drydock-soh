// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The tables of textures.rs. The game's texture library, by TEX_LIBRARY id (OpenShoresMain@ae5f268
//! src/lib/graphics/autexturelib.h:13-144), without the TEXLIB_ prefix; labels and files from the AuTextureLibItem table
//! (OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:48-437); roles and flags read off the pictures. And the
//! techniques the community samples use.

/// Name, label, file, [width, height], what it suits, whether it repeats, and whether it may be turned a quarter turn. The
/// ones from 122 on are a newer client's: they repeat sideways only, up and down UVs past the image show its edge row. The
/// hull platings are what the game shows in slot 1 for each hull material (OpenShoresMain@5972fc2
/// src/lib/graphics/augleffects.cpp:828-866).
pub(super) type LibraryRow = (&'static str, &'static str, &'static str, [f64; 2], &'static str, bool, bool);

pub(super) static LIBRARY: &[LibraryRow] = &[
    ("ConstructionZone", "Construction Zone", "ConstructionZone.png", [256.0, 256.0], "sign sheet: a MEN WORKING sign, a DANGER sign and two hazard stripes on a clear background (70% clear)", false, false),
    ("ConcreteHeavy", "Concrete Heavy", "ConcreteHeavy.png", [256.0, 256.0], "ground or wall: rough concrete", true, true),
    ("Tarmac", "Tarmac", "Tarmac.png", [256.0, 256.0], "ground: tarmac, landing pads", true, true),
    ("DirtSmooth", "Dirt Smooth", "DirtSmooth.png", [256.0, 256.0], "ground: smooth dirt", true, true),
    ("CobblestoneLight", "Cobblestone Light", "CobblestoneLight.png", [256.0, 256.0], "ground: light cobblestones", true, true),
    ("DirtCrackedSmooth", "Dirt Cracked Smooth", "DirtCrackedSmooth.png", [256.0, 256.0], "ground: cracked dirt", true, true),
    ("RockTan", "Rock Tan", "RockTan.png", [256.0, 256.0], "ground or wall: tan rock", true, true),
    ("SnowModerate", "Snow", "SnowModerate.png", [256.0, 256.0], "ground: snow", true, true),
    ("IceModerate", "Ice Moderate", "IceModerate.png", [256.0, 256.0], "ground: ice", true, true),
    ("ConcreteDarkModerate", "Concrete Dark Moderate", "ConcreteDarkModerate.png", [256.0, 256.0], "ground or wall: dark concrete (the AEC samples paint it on Decal parts)", true, true),
    ("DirtCoarse", "Dirt Coarse", "DirtCoarse.png", [256.0, 256.0], "ground: coarse dirt", true, true),
    ("DirtGray", "Dirt Gray", "DirtGray.png", [256.0, 256.0], "ground: gray dirt", true, true),
    ("DirtHeavy", "Dirt Heavy", "DirtHeavy.png", [256.0, 256.0], "ground: heavy dirt", true, true),
    ("DirtModerate", "Dirt Moderate", "DirtModerate.png", [256.0, 256.0], "ground: dirt", true, true),
    ("Pebbles", "Pebbles", "Pebbles.png", [256.0, 256.0], "ground: pebbles", true, true),
    ("RockBrown", "Rock Brown", "RockBrown.png", [256.0, 256.0], "ground or wall: brown rock", true, true),
    ("RockBrownModerate", "Rock Brown Moderate", "RockBrownModerate.png", [256.0, 256.0], "ground or wall: brown rock", true, true),
    ("RockGrayCoarse", "Rock Gray Coarse", "RockGrayCoarse.png", [256.0, 256.0], "ground or wall: coarse gray rock", true, true),
    ("RockGrayHeavy", "Rock Gray Heavy", "RockGrayHeavy.png", [256.0, 256.0], "ground or wall: gray rock", true, true),
    ("RockGrayModerate", "Rock Gray Moderate", "RockGrayModerate.png", [256.0, 256.0], "ground or wall: gray rock", true, true),
    ("RockGraySmooth", "Rock Gray Smooth", "RockGraySmooth.png", [256.0, 256.0], "ground or wall: smooth gray rock", true, true),
    ("RockRedHeavy", "Rock Red Heavy", "RockRedHeavy.png", [256.0, 256.0], "ground or wall: red rock", true, true),
    ("RockRedModerate", "Rock Red Moderate", "RockRedModerate.png", [256.0, 256.0], "ground or wall: red rock", true, true),
    ("RockRedSmooth", "Rock Red Smooth", "RockRedSmooth.png", [256.0, 256.0], "ground or wall: smooth red rock", true, true),
    ("SandSmooth", "Sand", "SandSmooth.png", [256.0, 256.0], "ground: sand", true, true),
    ("Magma", "Lava", "Magma.png", [256.0, 256.0], "ground: lava (every texel partly transparent)", true, true),
    ("SeaWater", "Sea Water", "SeaWater.png", [256.0, 256.0], "water surface", true, true),
    ("SupercooledLiquid", "Supercooled Liquid", "SupercooledLiquidMedium.png", [256.0, 256.0], "liquid surface", true, true),
    ("AlabasterTile1", "Tile White Diagonal", "AlabasterTile1.png", [256.0, 256.0], "floor or wall: white tiles laid on the diagonal", true, true),
    ("AlabasterTile2", "Tile White Square", "AlabasterTile2.png", [256.0, 256.0], "floor or wall: white square tiles", true, true),
    ("BlackRoundDots", "Black Round Dots", "BlackRoundDots.png", [256.0, 256.0], "floor: black studded (round dots) flooring", true, true),
    ("BlackRoundDotsBig", "Black Round Dots Big", "BlackRoundDotsBig.png", [256.0, 256.0], "floor: black studded flooring, large dots", true, true),
    ("BlackTechnoGothicTile", "Black Techno Gothic Tile", "BlackTechnoGothicTile.png", [256.0, 256.0], "floor or wall: black techno-gothic tile", true, false),
    ("BlueWhiteWallPanel", "Wall Blue White", "BlueWhiteWallPanel.png", [256.0, 256.0], "interior wall: blue wall over white wainscot paneling; repeats across, floor to wall top within one tile", true, false),
    ("BrickLight", "Brick Light", "BrickLight.png", [256.0, 256.0], "wall: light brick", true, false),
    ("BrickWall", "Brick Wall", "BrickWall.png", [256.0, 256.0], "wall: brick", true, false),
    ("BronzeMetal", "Gold", "BronzeMetal.png", [256.0, 256.0], "metal: gold color (shown as Gold)", true, true),
    ("CeilingMetal", "Ceiling Metal", "CeilingMetal.png", [256.0, 256.0], "ceiling: metal", true, false),
    ("Concrete", "Concrete", "Concrete.png", [256.0, 256.0], "ground or wall: concrete", true, true),
    ("ConcretePrestressed", "Wall Concrete", "ConcretePrestressed.png", [256.0, 256.0], "wall: concrete panels (shown as Wall Concrete)", true, false),
    ("CopperTubes", "Copper Tubes", "CopperTubes.png", [256.0, 256.0], "pipes: copper tubes", true, false),
    ("DirtCrackedModerate", "Dirt Cracked Moderate", "DirtCrackedModerate.png", [256.0, 256.0], "ground: cracked dirt", true, true),
    ("DirtRocky", "Dirt Rocky", "DirtRocky.png", [256.0, 256.0], "ground: rocky dirt", true, true),
    ("DryWall", "Wall Gypsum", "DryWall.png", [256.0, 256.0], "interior wall: gypsum board", true, false),
    ("FloorMetal", "Tile Metal", "FloorMetal.png", [256.0, 256.0], "floor: metal tiles (shown as Tile Metal)", true, true),
    ("Grass", "Grass", "Grass.png", [256.0, 256.0], "ground: grass", true, true),
    ("IceSmooth", "Ice Smooth", "IceSmooth.png", [256.0, 256.0], "ground: smooth ice", true, true),
    ("Logs", "Logs", "Logs.png", [256.0, 256.0], "wall: logs", true, false),
    ("LogsRough", "Logs Rough", "LogsRough.png", [256.0, 256.0], "wall: rough logs; slot 1 shows it on a wood hull", true, false),
    ("MarbleGreenGold", "Marble Green Gold", "MarbleGreenGold.png", [256.0, 256.0], "floor or wall: green and gold marble", true, true),
    ("Marble", "Marble", "Marble.png", [256.0, 256.0], "floor or wall: marble", true, true),
    ("MarbleTileWhiteBlackSquares", "Tile White Black", "MarbleTileWhiteBlackSquares.png", [256.0, 256.0], "floor: white and black tiles", true, true),
    ("MetalBeaten", "Magmium", "MetalBeaten.png", [256.0, 256.0], "metal: beaten (shown as Magmium)", true, true),
    ("MetalCeilingGold", "Ceiling Gold", "MetalCeilingGold.png", [256.0, 256.0], "ceiling: gold metal panels", true, false),
    ("MetalCeilingSilver", "Ceiling Silver", "MetalCeilingSilver.png", [256.0, 256.0], "ceiling: silver metal panels", true, false),
    ("MetalGreenShiny", "Vulcium", "MetalGreenShiny.png", [256.0, 256.0], "metal: green and shiny (shown as Vulcium)", true, false),
    ("MetalGrillHoles", "Grill Metal Holes", "MetalGrillHoles.png", [256.0, 256.0], "grille: metal with round holes", true, true),
    ("MetalPlateBox", "Plate Metal Box", "MetalPlateBox.png", [256.0, 256.0], "hull or deck plating: metal plates, box pattern; slot 1 shows it on a metal hull", true, true),
    ("MetalPlateSquares", "Plate Metal Squares", "MetalPlateSquares.png", [256.0, 256.0], "hull or deck plating: metal plates, squares", true, true),
    ("MetalPlateX", "Plate Metal X", "MetalPlateX.png", [256.0, 256.0], "hull or deck plating: metal plates, X bracing", true, true),
    ("MetalScratchBumps", "Metal Scratch Bumps", "MetalScratchBumps.png", [256.0, 256.0], "metal: scratched and bumped", true, true),
    ("MetalScratchRust", "Metal Scratch Rust", "MetalScratchRust.png", [256.0, 256.0], "metal: scratched and rusty (Normandy uses it under gray paint for its light-strip accents)", true, true),
    ("MetalTread", "Metal Tread", "MetalTread.png", [256.0, 256.0], "floor: metal tread plate", true, false),
    ("Obsidian", "Marble Obsidian", "Obsidian.png", [256.0, 256.0], "floor or wall: obsidian (shown as Marble Obsidian)", true, true),
    ("OSB", "OSB", "OSB.png", [256.0, 256.0], "wood: oriented strand board", true, true),
    ("PopcornCeilingHeavy", "Popcorn Ceiling Heavy", "PopcornCeilingHeavy.png", [256.0, 256.0], "ceiling: heavy popcorn plaster", true, true),
    ("PopcornCeilingLight", "Popcorn Ceiling Light", "PopcornCeilingLight.png", [256.0, 256.0], "ceiling: light popcorn plaster", true, true),
    ("RedWhiteWallPanel", "Wall Red White", "RedWhiteWallPanel.png", [256.0, 256.0], "interior wall: red wall over white wainscot paneling; repeats across, floor to wall top within one tile", true, false),
    ("SeaDark", "Sea Dark", "SeaDark.png", [256.0, 256.0], "water surface, dark", true, true),
    ("SeaLight", "Sea Light", "SeaLight.png", [256.0, 256.0], "water surface, light", true, true),
    ("SeaMedium", "Sea Medium", "SeaMedium.png", [256.0, 256.0], "water surface", true, true),
    ("ShakeShingles", "Shingles Shake", "ShakeShingles.png", [256.0, 256.0], "roof: shake shingles", true, false),
    ("ShinglesAsphalt", "Shingles Asphalt", "ShinglesAsphalt.png", [256.0, 256.0], "roof: asphalt shingles", true, false),
    ("StainedGlassAbstract", "Stained Glass Abstract", "StainedGlassAbstract.png", [256.0, 256.0], "window: an abstract stained-glass picture (every texel partly transparent)", false, false),
    ("StainedGlassAngels", "Stained Glass Angels", "StainedGlassAngels.png", [256.0, 256.0], "window: a stained-glass picture of angels (every texel partly transparent)", false, false),
    ("StainedGlassAnimals", "Stained Glass Animals", "StainedGlassAnimals.png", [256.0, 256.0], "window: a stained-glass picture of animals", false, false),
    ("StainedGlassDeity", "Stained Glass Deity", "StainedGlassDeity.png", [256.0, 256.0], "window: a stained-glass picture of a deity (every texel partly transparent)", false, false),
    ("StainedGlassLaborers", "Stained Glass Laborers", "StainedGlassLaborers.png", [256.0, 256.0], "window: a stained-glass picture of laborers (every texel partly transparent)", false, false),
    ("StainedGlassSunMoon", "Stained Glass Sun Moon", "StainedGlassSunMoon.png", [256.0, 256.0], "window: a stained-glass picture of the sun and moon (every texel partly transparent)", false, false),
    ("StoneFloorTileSquares", "Tile Stone", "StoneFloorTileSquares.png", [256.0, 256.0], "floor: square stone tiles", true, true),
    ("StoneTileGreenTanTriangles", "Tile Green Tan Triangles", "StoneTileGreenTanTriangles.png", [256.0, 256.0], "floor: green and tan triangle tiles", true, false),
    ("StuccoPaintPlaster", "Stucco Light", "StuccoPaintPlaster.png", [256.0, 256.0], "wall: light stucco", true, true),
    ("StuccoWallPlaster", "Stucco Heavy", "StuccoWallPlaster.png", [256.0, 256.0], "wall: heavy stucco", true, true),
    ("TanMarble", "Marble Tan", "TanMarble.png", [256.0, 256.0], "floor or wall: tan marble", true, true),
    ("TerraCottaRoof", "Shingles Terra Cotta", "TerraCottaRoof.png", [256.0, 256.0], "roof: terracotta shingles", true, false),
    ("ThomasCole1Savage", "Artwork Thomas Cole 1.Savage", "ThomasCole.1.Savage.png", [256.0, 256.0], "artwork: a painting, Thomas Cole, The Course of Empire: The Savage State", false, false),
    ("ThomasCole2Pastoral", "Artwork Thomas Cole 2.Pastoral", "ThomasCole.2.Pastoral.png", [256.0, 256.0], "artwork: a painting, Thomas Cole, The Course of Empire: The Arcadian or Pastoral State", false, false),
    ("ThomasCole3Consummation", "Artwork Thomas Cole 3.Consummation", "ThomasCole.3.Consummation.png", [256.0, 256.0], "artwork: a painting, Thomas Cole, The Course of Empire: The Consummation of Empire", false, false),
    ("ThomasCole4Destruction", "Artwork Thomas Cole 4.Destruction", "ThomasCole.4.Destruction.png", [256.0, 256.0], "artwork: a painting, Thomas Cole, The Course of Empire: Destruction", false, false),
    ("ThomasCole5Desolation", "Artwork Thomas Cole 5.Desolation", "ThomasCole.5.Desolation.png", [256.0, 256.0], "artwork: a painting, Thomas Cole, The Course of Empire: Desolation", false, false),
    ("TileJade", "Tile Jade", "TileJade.png", [256.0, 256.0], "floor or wall: jade tiles", true, true),
    ("VentBlack", "Grill Black", "VentBlack.png", [256.0, 256.0], "grille: black vent", true, false),
    ("VentCopper", "Grill Copper", "VentCopper.png", [256.0, 256.0], "grille: copper vent", true, false),
    ("VentWhite", "Grill White", "VentWhite.png", [256.0, 256.0], "grille: white vent", true, false),
    ("WallCargo", "Wall Cargo", "WallCargo.png", [256.0, 256.0], "interior wall: cargo bay wall", true, false),
    ("WallKnockdown", "Knockdown", "WallKnockdown.png", [256.0, 256.0], "wall: knockdown plaster", true, true),
    ("WallMetal", "Wall Metal", "WallMetal.png", [256.0, 256.0], "wall or hull: metal wall panels (Normandy stretches it under paint on most faces)", true, false),
    ("WallPipes", "Wall Pipes", "WallPipes.png", [256.0, 256.0], "wall: pipework", true, false),
    ("WoodBare", "Wood Bare", "WoodBare.png", [256.0, 256.0], "wood: bare boards", true, false),
    ("WoodFloorTile", "Tile Wood", "WoodFloorTile.png", [256.0, 256.0], "floor: wood parquet", true, true),
    ("WoodLattice", "Wood Lattice", "WoodLattice.png", [256.0, 256.0], "wood: lattice", true, true),
    ("WoodPlanksBeams", "Wood Planks Beams", "WoodPlanksBeams.png", [256.0, 256.0], "wood: planks and beams", true, false),
    ("WoodSidingPainted", "Wood Siding Painted", "WoodSidingPainted.png", [256.0, 256.0], "wall: painted wood siding", true, false),
    ("WoodSiding", "Wood Siding", "WoodSiding.png", [256.0, 256.0], "wall: wood siding; slot 1 shows it on a lumber hull", true, false),
    ("WoodTileRustic", "Tile Wood Rustic", "WoodTileRustic.png", [256.0, 256.0], "floor: rustic wood tiles", true, false),
    ("WoodWallStuds", "Wall Wood Studs", "WoodWallStuds.png", [256.0, 256.0], "wall: bare wood studs", true, false),
    ("MetalBrushed", "Metal Brushed", "MetalBrushed.png", [256.0, 256.0], "metal: brushed (the grain runs one way)", true, false),
    ("GrillBlackOblongHoles", "Grill Black Oblong Holes", "GrillBlackOblongHoles.png", [256.0, 256.0], "grille: black with oblong holes", true, false),
    ("MagmiumPlateBox", "Plate Magmium Box", "MagmiumPlateBox.png", [256.0, 256.0], "hull or deck plating: magmium plates, box pattern; slot 1 shows it on a magmium hull", true, true),
    ("MagmiumPlateSquares", "Plate Magmium Squares", "MagmiumPlateSquares.png", [256.0, 256.0], "hull or deck plating: magmium plates, squares", true, true),
    ("MagmiumPlateX", "Plate Magmium X", "MagmiumPlateX.png", [256.0, 256.0], "hull or deck plating: magmium plates, X bracing", true, true),
    ("VulciumPlateBox", "Plate Vulcium Box", "VulciumPlateBox.png", [256.0, 256.0], "hull or deck plating: vulcium plates, box pattern; slot 1 shows it on a vulcium hull", true, true),
    ("VulciumPlateSquares", "Plate Vulcium Squares", "VulciumPlateSquares.png", [256.0, 256.0], "hull or deck plating: vulcium plates, squares", true, true),
    ("VulciumPlateX", "Plate Vulcium X", "VulciumPlateX.png", [256.0, 256.0], "hull or deck plating: vulcium plates, X bracing", true, true),
    ("Decals", "Decals and Signs", "Decals.png", [1024.0, 1024.0], "decal sheet: signs and markings in one 1024x1024 atlas, mostly clear; a face shows one by its UVs", false, false),
    ("Fabric", "Fabric", "Fabric.png", [256.0, 256.0], "upholstery or fabric (AEC Draco layers it over its Steel Walls slot)", true, true),
    ("StoneWall", "Stone", "StoneWall.png", [256.0, 256.0], "wall: stone; slot 1 shows it on a stone hull", true, false),
    ("AdamantinePlateBox", "Plate Adamantine Box", "AdamantinePlateBox.png", [256.0, 256.0], "hull or deck plating: adamantine plates, box pattern; slot 1 shows it on a adamantine hull", true, true),
    ("AdamantinePlateSquares", "Plate Adamantine Squares", "AdamantinePlateSquares.png", [256.0, 256.0], "hull or deck plating: adamantine plates, squares", true, true),
    ("AdamantinePlateX", "Plate Adamantine X", "AdamantinePlateX.png", [256.0, 256.0], "hull or deck plating: adamantine plates, X bracing", true, true),
    ("ChainLink", "Chain Link Fence", "ChainLinkFence.png", [173.0, 206.0], "fence: chain link, 90% clear (a cut-out), 173x206", true, false),
    ("SandBags", "Sand Bags", "SandBagWall.png", [512.0, 256.0], "wall: sandbags, 512x256", true, false),
    ("OldSpacecraft", "Old Spacecraft", "txSpacecraft0Lit.png", [256.0, 8192.0], "a tall sheet of small tiles (256 by 8192) that repeats sideways only", false, false),
    ("OldBuildingWood", "Old Building Wood", "txBuildingWood.png", [256.0, 8192.0], "a tall sheet of small tiles (256 by 8192) that repeats sideways only", false, false),
    ("OldBuildingLumber", "Old Building Lumber", "txBuildingLumber.png", [256.0, 8192.0], "a tall sheet of small tiles (256 by 8192) that repeats sideways only", false, false),
    ("OldBuildingStone", "Old Building Stone", "txBuildingStone.png", [256.0, 8192.0], "a tall sheet of small tiles (256 by 8192) that repeats sideways only", false, false),
    ("OldBuildingMetal", "Old Building Metal", "txBuildingMetal.png", [256.0, 8192.0], "a tall sheet of small tiles (256 by 8192) that repeats sideways only", false, false),
    ("OldBuildingMagmium", "Old Building Magmium", "txBuildingMagmium.png", [256.0, 8192.0], "a tall sheet of small tiles (256 by 8192) that repeats sideways only", false, false),
    ("OldBuildingVulcium", "Old Building Vulcium", "txBuildingVulcium.png", [256.0, 8192.0], "a tall sheet of small tiles (256 by 8192) that repeats sideways only", false, false),
];

/// A technique's name, the samples it is seen in, and how it is made.
pub(super) static TECHNIQUES: &[(&str, &[&str], &str)] = &[
    (
        "paint over a cheap texture",
        &[
            "Normandy: Hull parts 33-36 (WallMetal at about 246 ft a repeat, painted at alpha 0.6-0.8)",
            "AEC Draco: Hull part 8921",
            "AEC Starseeker: Hull parts 8982, 8983, 9020",
            "Lancer: Mesh faces (1,702 HSV-painted)",
        ],
        // source: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:79-81
        "Paint mixes over the texel by the paint alpha before lighting. Stretch a library or generated texture large and paint at alpha 0.6-0.9: the color is the paint, and the texture shows through as grime. At alpha 1 the paint replaces the texture.",
    ),
    (
        "zero UVs as flat color",
        &[
            "Normandy: Mesh parts 770-776 (121 of its Mesh parts)",
            "AEC Draco: Mesh 8642, and slot 0 across its hull",
            "AEC Starseeker: Mesh 9431, 9441",
            "Lancer: Mesh 608",
        ],
        "Set every UV of the face to (0, 0): it samples one texel, so it shows one flat color; paint it the color you want. The 'flat colour' look does this.",
    ),
    (
        "thin offset overlays (decals and inlays)",
        &[
            "Pelican: Hull faces on slot 4 (its decal sheet), 0.005-0.03 ft above the skin",
            "AEC Draco: Decal parts 8904-8910 (56 in all)",
            "AEC Starseeker: Decal parts 9022, 9453, 9454 (106 in all)",
            "Regalia: inlay faces over its base slot 10",
        ],
        // source: OpenShoresMain@5972fc2 src/lib/atom/entities/design/dadesigner.cpp:4566-4599; OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2265-2276
        "Lay a second face 0.005-0.15 ft over the surface, facing the same way, carrying a cut-out sheet. A Decal part is always drawn blended with a polygon offset, so it may lie in the very plane; other parts blend only when their opacity is below 1. decal() and markingLayer() make these, at opacity 0.99.",
    ),
    (
        "effects used as lights (light strips)",
        &[
            "Normandy: Room part 1533 (64 of its 67 capacitor faces are white at self-illumination 1, effect UVs over the frame)",
            "Lancer: Mesh parts 142, 277 (64 capacitor faces, no effect UVs)",
            "AEC Starseeker: Mesh 9118, 9190, 9409",
            "AEC Draco: Mesh 8942",
        ],
        // source: OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:15831, 15904-15905, 15975-15978; OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:111-114
        "Give the face the capacitor effect (30): it animates whenever the ship has capacitor charge, at 6 frames a second. Add self-illumination 1 and lay the effect UVs over the frame. The 'light strip' look does this. Power Plant (7) and Life Support (5) also loop while their systems run. The frame is 32 x 32 texels of blue cells, about half covered, mixed over whatever the face shows, and 'frame' lays a whole one over each face, so on many small faces it reads as speckle. Drydock's STARFLEET_PRESETS nacelleGrille and deflectorGlow are blue and drawn to wear this look; give bussardGlow self-illumination 1 alone, or the cells cover its red.",
    ),
    (
        "self-illumination for interiors",
        &[
            "Pelican: every Room face (4,149)",
            "AEC Starseeker: Room faces (3,589)",
            "Normandy: Room faces (1,133)",
        ],
        // source: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.v.glsl:67 (per-vertex lighting); OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:88 (per-pixel)
        "Self-illumination mixes the lit color toward white before the texture multiplies it, so 1 shows the texture at full brightness whatever the room light. Use 0.4-1 on room surfaces that would otherwise sit dark.",
    ),
    (
        "turret as a detailed prop",
        &[
            "Lancer: turrets 928 and 929, the two 'sentry' stormtroopers (3,452 faces each in state 0 on one 256x256 atlas; working weapon turrets)",
            "Normandy: turret 1589, the galaxy map (1,560 faces in state 0 on its Milky Way image)",
        ],
        "A turret holds its own meshes, and the game draws them whatever the weapon. Build or import a model into the turret's base mesh (state 0), atlas-map it onto one custom image, keep the gun mesh tiny, and choose its role: a working weapon dressed as a figure, or a static display. Whether the base turns to track targets is unverified.",
    ),
    (
        "own image, animating",
        &[
            "Lancer: Mesh parts 142, 277 (its intr_medicalroof_a image under the capacitor effect, effect UVs all zero)",
            "Normandy: Room part 1533 (MetalScratchRust under the capacitor effect, effect UVs a thin sliver)",
        ],
        // source: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/H_PatternVert.glsl:96-104 (the shaders' one use of time); OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2265-2276;
        // OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:116-117; OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17769-17925
        "The image itself can't animate (the surface shaders use time only to flicker the windows of a face look), but the capacitor frames play over it: put the image on the face and set the capacitor effect (30). Effect UVs over the frame give the moving cell pattern; all zero gives a pulsing tint. STARFLEET_PRESETS lcarsPanel draws a screen image for this. The 'animated sign' look sets opacity 0.8 in front of a white backing face: below 1 the face is blended, so the white shows through and brightens it, and the effect lifts the alpha so it stays strong. Make the backing's opacity exactly 1: blended faces aren't sorted, so one behind another may be lost.",
    ),
    (
        "set dressing in the room's group",
        &[
            "Normandy: all 142 Mesh parts (770-776, ...)",
            "Lancer: 59 of 61 Mesh parts (93, 95, 384, ...)",
            "AEC Starseeker: 138 of 266 Mesh parts",
        ],
        "Give furniture and fittings the group name of the Room they stand in: such meshes are drawn with the room and lit by its Bright, Dim or Dark state. Meshes in another group, or none, get the outside light, as do screens, panels and Decals. A sunlit room (the default) also gets the suns, through its walls: the game casts no shadows unless the player turns them on. A Room whose group has no room void is Dark.",
    ),
    (
        "per-vertex glow for mood light",
        &[
            "Normandy: Mesh 770-776, Room 750, 751, 993, Door 613, 622, Turret 1530, 1589",
            "AEC Draco: Room 8727, landing gear 8784, 8802",
        ],
        // source: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.v.glsl:70 (per-vertex lighting);
        // OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:89 (per-pixel); OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:6452-6491
        "Each vertex carries an RGB glow added after lighting and self-illumination, blended across the triangle. Room light is only Dark, Dim or Bright and never colored, so colored mood light comes from glow. It only adds: a dark glow does nothing in a bright room.",
    ),
    (
        "self-lit ceilings",
        &[
            "AEC Starseeker: Room 8985 (self-illumination 0.6 on 89 of its 90 faces), 9432, 9434",
            "Normandy: Room 753 (108 of its 186 faces self-lit), 750, 1052, 1053",
            "Regalia: Room 317, 319, 322",
            "Lancer: Room 117, 119",
        ],
        // source: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/H_SunLight.glsl:370-371
        "Ambient light is hemispherical: up-facing faces get all of it, ceilings none. Give ceiling faces self-illumination (0.4-1) or glow, or they look near black.",
    ),
    (
        "lenses as glow props",
        &[
            "Lancer: NavLightLens 514-529 (34, group 'lights')",
            "Regalia: LightLens 210, 226, 228 (60 in all)",
            "Pelican: StrobeLens 235, 237, 239; NavLightLens 231-236",
        ],
        // source: OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3183-3227, 13595-13621, 1104-1106
        "A lens is a Mesh drawn with a glow color while its switch is on: every LightLens, StrobeLens or RotatingBeaconLens in a design shares one color, and each NavLightLens keeps its own. They glow but light nothing else. A StrobeLens flashes about once a second.",
    ),
    (
        "name, flag and world-map parts as signs",
        &[
            "Normandy: BerthName 827-845 (19), EmpireFlag 172, 176, ShipName 177, 179, EmpireName 170, 175",
            "AEC Starseeker: StatusWorldMap 8961, 8968 (86 in all), StatusAlert 8962, 8966",
            "AEC Draco: EmpireFlag 8660, 8690, ShipName 8599, 8827",
        ],
        // source: OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:14981-15611; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22231-22270
        "These quads draw live text or pictures: the ship's, captain's, berth occupant's or empire's name, the empire's flag, the current planet's map, the alert state. Place them as signs and give them self-illumination 1 so they read in a dark room (a flag loses it on a ship, where its quad is remade to the flag's shape). They can't be bent, and the game picks the font. A BerthName shows only when it names a berth.",
    ),
    (
        "door frames as animated props",
        &[
            "AEC Starseeker: Door 9005, 9093, 9435 (self-lit; 50 doors)",
            "Normandy: Door 613, 622, 996, 1004 (self-lit and glowing)",
            "AEC Draco: Door 8652, 8661",
        ],
        // source: OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:13322-13350
        "A door draws the mesh of its current state, stepping back to the nearest earlier state that has one: Closed, Open10 to Open90, Open. Meshes in the in-between states make it sweep, and a prop can appear only when open. It moves only when used, and with no Open mesh it vanishes when open.",
    ),
    (
        "glass",
        &[
            "Normandy: Window 1298, 1317, 1321",
            "AEC Starseeker: Window 8989, 8991 (92 in all)",
            "Regalia: Window 266, 268",
        ],
        // source: OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2265-2276; OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:6402-6453, 3505-3515, 17769-17925
        "Opacity below 1 sends a face to the blended pass; about 0.6 reads as glass. A Window in a Room's group also takes that room's light as a glow; one whose group is no room's is a facade, lit at random (60% bright, 15% dim, 25% dark). Glass shows from its front only. A Window is drawn before the hull's blended faces and decals below opacity 1, and writes depth, so such markings seen through it are hidden. The 'glass' look sets 0.6.",
    ),
];
