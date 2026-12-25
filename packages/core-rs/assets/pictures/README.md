# The game's own pictures

These 972 files are the pictures the game draws on parts that carry their own image: status screens, access panels, station consoles and the world map. Drydock's renderer draws them from here (`packages/core-rs/rust/src/render/own_textures.rs`), so they show with or without the v.7b2 archive (from about 2022).

| File | Shown on | Folder at ae5f268 (under resources/) |
|---|---|---|
| ScStatusAlert.png | Alert status screen (the part icon; aboard the game shows AlertGreen.png) | client/scene/bundle/data |
| AlertGreen.png | Alert status screen aboard a ship at rest | client/mail/data |
| LifeSupportStatus.png | Life support status screen | client/scene/shard-01/data |
| ScStatusMission.png | Mission status screen (the part icon) | client/scene/bundle/data |
| MissionStatus.bmp | Mission status screen aboard | atoms/bundle/data |
| AccessFTLDrive.png | FTL drive access panel | client/scene/shard-01/data |
| AccessLifeSupport.png | Life support access panel | client/scene/shard-01/data |
| AccessManeuverDrive.png | Maneuver drive access panel | client/scene/shard-01/data |
| AccessPowerPlant.png | Power plant access panel | client/scene/shard-01/data |
| AccessSensor.png | Sensor access panel | client/scene/shard-01/data |
| AccessShield.png | Shield access panel | client/scene/shard-01/data |
| AccessWeapon.png | Weapon access panel | client/scene/shard-01/data |
| AccessCapacitor.png | Capacitor access panel | client/scene/shard-01/data |
| txCnCConsole.bmp | Command station console | atoms/bundle/data |
| txDesignerConsole.bmp | Designer station console | atoms/bundle/data |
| ec_Console.bmp | Engineer station console | atoms/bundle/data |
| txConsoleWeapon.bmp | Fire control station console | atoms/bundle/data |
| pc_Console.bmp | Helm station console | atoms/bundle/data |
| txConsoleSurgery.bmp | Medic station console | atoms/bundle/data |
| txConsoleNav.bmp | Navigator station console | atoms/bundle/data |
| dc_Console.bmp | Power relay station console | atoms/bundle/data |
| sc_Console.bmp | Sensor station console | atoms/bundle/data |
| txConsoleShield.bmp | Shield station console | atoms/bundle/data |
| txConsoleTransporter.bmp | Transporter station console | atoms/bundle/data |
| ScStatusWorldMap.png | World map status screen (the part icon) | client/scene/bundle/data |
| ImperiumFlag.png | Empire Flag, in the designer (the game's designer draws this flag for every Empire Flag part) | client/scene/shard-01/data |
| WormholeSpace.png | World map status screen for a ship near no world | client/scene/shard-01/data |
| LifeSupportStatusIndicators.png | The air reading drawn over the life support status screen aboard | client/scene/shard-01/data |

## Every other image drawn on or for a design

The next 373 files (3,289,414 bytes) are the rest of the images the game draws on or for a ship or building design, so Drydock needs neither the game's designer nor the v.7b2 archive to show them. Each is in exactly one folder of the official tree. The pictures folder holds 401 images in all, 5,044,962 bytes (about 5.0 MB).

### Effect frames (106 files, 997,660 bytes)

The frames of the surface effects a face can carry (FTL, life support, maneuver, power plant, sensor, shield, transporter, warp, weapon, wormhole and damage), from the game's effect table (`OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:439-652`).

Folder `textures/ships/data` (106): EffBlank.png, EffCapacitor1.png, EffCapacitor2.png, EffCapacitor3.png, EffCapacitor4.png, EffCapacitor5.png, EffCapacitor6.png, EffDamage1.png, EffDamage2.png, EffDamage3.png, EffDamage4.png, EffDamage5.png, EffDamage6.png, EffDamage7.png, EffDamage8.png, EffDamage9.png, EffFTL1.png, EffFTL2.png, EffFTL3.png, EffFTL4.png, EffFTL5.png, EffFTL6.png, EffFTLLow1.png, EffFTLLow2.png, EffFTLLow3.png, EffFTLLow4.png, EffFTLLow5.png, EffFTLLow6.png, EffLifeSupport1.png, EffLifeSupport2.png, EffLifeSupport3.png, EffLifeSupport4.png, EffLifeSupport5.png, EffLifeSupport6.png, EffManeuver1.png, EffManeuver2.png, EffManeuver3.png, EffManeuver4.png, EffManeuver5.png, EffManeuver6.png, EffManeuverLow1.png, EffManeuverLow2.png, EffManeuverLow3.png, EffManeuverLow4.png, EffManeuverLow5.png, EffManeuverLow6.png, EffPowerPlant1.png, EffPowerPlant2.png, EffPowerPlant3.png, EffPowerPlant4.png, EffPowerPlant5.png, EffPowerPlant6.png, EffSensor1.png, EffSensor2.png, EffSensor3.png, EffSensor4.png, EffSensor5.png, EffSensor6.png, EffShield1.png, EffShield2.png, EffShield3.png, EffShield4.png, EffShield5.png, EffShield6.png, EffTransporter1.png, EffTransporter2.png, EffTransporter3.png, EffTransporter4.png, EffTransporter5.png, EffTransporter6.png, EffTransporterLow1.png, EffTransporterLow2.png, EffTransporterLow3.png, EffTransporterLow4.png, EffTransporterLow5.png, EffTransporterLow6.png, EffWarp1.png, EffWarp2.png, EffWarp3.png, EffWarp4.png, EffWarp5.png, EffWarp6.png, EffWeapon1.png, EffWeapon2.png, EffWeapon3.png, EffWeapon4.png, EffWeapon5.png, EffWeapon6.png, EffWormNeg1.png, EffWormNeg2.png, EffWormNeg3.png, EffWormNeg4.png, EffWormNeg5.png, EffWormNeg6.png, EffWormNeu1.png, EffWormNeu2.png, EffWormNeu3.png, EffWormNeu4.png, EffWormNeu5.png, EffWormNeu6.png, EffWormPos1.png, EffWormPos2.png, EffWormPos3.png, EffWormPos4.png, EffWormPos5.png, EffWormPos6.png


### Designer own pictures (29 files, 176,456 bytes)

The pictures the game's designer draws on icon parts: berths, posts, parking and launch spots, the game table, contrail emitter, drop pod, operating table, transporter pad, landing system, light bulbs, camera, trees, shrubs, the walk path of an Old Plan and the turret console.

Folder `atoms/bundle/data` (1): txTurretConsole.bmp

Folder `client/mail/data` (10): Captain.png, Crewman.png, Officer.png, Passenger.png, Troop.png, dp_ContrailEmitter.png, dp_DropPod.png, dp_GameTable.png, dp_OperatingTable.png, dp_TransporterPad.png

Folder `client/scene/bundle/data` (13): ScCamera.png, ScCitizen.png, ScLaunchSpaceVehicle.png, ScLivestock.png, ScParkGroundVehicle.png, ScParkRocket.png, ScParkSpaceVehicle.png, ScParkSpacecraft.png, ScParkWaterVehicle.png, ScShrub.png, ScTree.png, ScTroop.png, ScWalkPath.png

Folder `client/scene/shard-01/data` (5): it_HandCraft.png, txLandingSystem.png, txLightHeadlight.png, txLightOmni.png, txLightStreetLight.png


### In-flight and around-the-design images (11 files, 448,559 bytes)

The four other alert states, the engine streak, particle and smoke sprites, the shield bubble and the tractor beam.

Folder `atoms/bundle/data` (5): BeamTractor.png, EngineStreak.png, particle.bmp, smoke.png, stunsprite.png

Folder `atoms/shards/02/data` (1): TerNoise.png

Folder `atoms/shards/06/data` (1): ShieldScram.png

Folder `client/mail/data` (4): AlertRedBright.png, AlertRedDim.png, AlertYellowBright.png, AlertYellowDim.png


### Station and console screen pieces (227 files, 1,666,739 bytes)

The pieces drawn on station and console faces while someone works a station: the engineer, power relay, sensor, weapon and transporter screens, the console lower panels and the building consoles, the surgery patients, the sensor range and repair pictures, and the old console model's texture.

Folder `atoms/bundle/data` (226): BldConsoleShield.bmp, BldConsole_Lower.bmp, ConAcid.png, ConBandage.png, ConDisease.png, ConFire.png, ConImplant1.png, ConImplant2.png, ConImplant3.png, ConParalysis.png, ConPoison.png, ConPregnant1.png, ConPregnant2.png, ConPregnant3.png, ConPregnant4.png, ConSelection.png, DieingPatient.png, FemalePatient.png, LivePatient.png, MalePatient.png, SensorRange.png, ac_Blank16x16.bmp, conRepairs0.png, conRepairs1.png, conRepairs2.png, conRepairs3.png, dc_DestinationConnect.bmp, dc_DestinationCoupling.bmp, dc_DestinationDamage.bmp, dc_DestinationDisconnect.bmp, dc_DestinationPower.bmp, dc_DestinationPower1.bmp, dc_DestinationPower2.bmp, dc_PowerPlant0.bmp, dc_PowerPlant1.bmp, dc_PowerPlant2.bmp, dc_PowerPlant3.bmp, dc_PowerPlant4.bmp, dc_PowerPlantDamage.bmp, dc_PowerPlantRed.png, dc_ShuntOff.bmp, dc_ShuntOn.bmp, dc_ShuntOn1.bmp, dc_ShuntOn2.bmp, dc_SourceConnect.bmp, dc_SourceCoupling.bmp, dc_SourceDamage.bmp, dc_SourceDisconnect.bmp, dc_SourcePower.bmp, dc_SourcePower1.bmp, dc_SourcePower1O.bmp, dc_SourcePower2.bmp, dc_SourcePower2O.bmp, dc_SourcePowerO.bmp, dc_SystemArrows.png, dc_TracesBg.png, ec_AccelSkew.bmp, ec_FTLBlank.png, ec_FTLFuelOff.bmp, ec_FTLFuelOn.bmp, ec_FTLSelect.png, ec_FTLSelectBlack.png, ec_PowerOff.bmp, ec_PowerOn.bmp, ec_PowerPark.bmp, ec_StatusLightGreen.bmp, ec_StatusLightOff.bmp, ec_StatusLightPurple.bmp, ec_StatusLightYellow.bmp, ec_StatusLightYellowDim.bmp, ec_TurnRateSkew.bmp, ec_VAccelSkew.bmp, ec_Warp1.png, ec_Warp2.png, ec_Warp3.png, ec_Warp4.png, ec_Warp5.png, ec_Warp6.png, ec_Warp7.png, ec_Warp8.png, ec_Warp9.png, ec_WarpCharged1.bmp, ec_WarpCharged2.bmp, ec_WarpCharged3.bmp, ec_WarpDischarge1.bmp, ec_WarpDischarge2.bmp, ec_WarpDischarge3.bmp, ec_WarpDischarge4.bmp, ec_WarpDischarge5.bmp, ec_WarpDischarge6.bmp, ec_WarpDormant.bmp, ec_WarpPrecharge1.bmp, ec_WarpPrecharge2.bmp, ec_WarpPrecharge3.bmp, ec_WarpPrecharge4.bmp, ec_WarpPrecharge5.bmp, ec_WarpPrecharge6.bmp, ec_WormChargeNegative.bmp, ec_WormChargeNeutral.bmp, ec_WormChargePositive.bmp, ec_WormCharged.bmp, ec_WormCharged2.bmp, ec_WormCharged3.bmp, ec_WormDischarge1.bmp, ec_WormDischarge2.bmp, ec_WormDischarge3.bmp, ec_WormDischarge4.bmp, ec_WormDischarge5.bmp, ec_WormDischarge6.bmp, ec_WormDormant.bmp, ec_WormNCharged1.bmp, ec_WormNCharged2.bmp, ec_WormNCharged3.bmp, ec_WormNDischarge1.bmp, ec_WormNDischarge2.bmp, ec_WormNDischarge3.bmp, ec_WormNDischarge4.bmp, ec_WormNDischarge5.bmp, ec_WormNDischarge6.bmp, ec_WormNPrecharge1.bmp, ec_WormNPrecharge2.bmp, ec_WormNPrecharge3.bmp, ec_WormNPrecharge4.bmp, ec_WormNPrecharge5.bmp, ec_WormNPrecharge6.bmp, ec_WormPrecharge1.bmp, ec_WormPrecharge2.bmp, ec_WormPrecharge3.bmp, ec_WormPrecharge4.bmp, ec_WormPrecharge5.bmp, ec_WormPrecharge6.bmp, pc_Altimeter.bmp, pc_AttitudeInd.png, pc_AttitudeIndBase.bmp, pc_AutoMode.png, pc_BeaconOff.bmp, pc_BeaconOn.bmp, pc_Compass.bmp, pc_EnemyRange.png, pc_FTLArrows.png, pc_FTLArrowsBlack.png, pc_FTLArrowsDim.png, pc_FTLCharging.png, pc_FTLDischarging.png, pc_FTLSelect.png, pc_FTLSelectBlack.png, pc_FTLSelectOff.png, pc_GearDown.png, pc_GearUp.png, pc_HullDoorsUnlocked.png, pc_HullDoorsUnlockedO.png, pc_LightOff.bmp, pc_LightOn.bmp, pc_ManeuverOff.bmp, pc_ManeuverOn.bmp, pc_ManeuverPark.bmp, pc_MaxAirBug.bmp, pc_Moored.bmp, pc_NavLightOff.bmp, pc_NavLightOn.bmp, pc_PlanetMode.png, pc_PowerPlantOff.bmp, pc_PowerPlantOn.bmp, pc_RingsBoth.bmp, pc_RingsOff.bmp, pc_RingsOn.bmp, pc_SectorMode.png, pc_StarMode.png, pc_StrobeOff.bmp, pc_StrobeOn.bmp, pc_SystemMode.png, pc_Throttle.bmp, pc_ThrottleBug.png, pc_Throttle_Rev.bmp, pc_Unmoored.bmp, pc_Warp1.png, pc_Warp2.png, pc_Warp3.png, pc_Warp4.png, pc_Warp5.png, pc_Warp6.png, pc_Warp7.png, pc_Warp8.png, pc_Warp9.png, pc_WormDormant.bmp, pc_WormIDormant.bmp, pc_WormIReady.bmp, pc_WormNDormant.bmp, pc_WormNReady.bmp, pc_WormReady.bmp, sc_CitiesOff.bmp, sc_CitiesOn.bmp, sc_EmpireOff.png, sc_EmpireOn.png, sc_EnemyOff.png, sc_EnemyOn.png, sc_FriendOff.png, sc_FriendOn.png, sc_LockOn.bmp, sc_NeutralOff.png, sc_NeutralOn.png, sc_PlanetsOff.bmp, sc_PlanetsOn.bmp, sc_Scan.bmp, sc_ScanInfoBase.png, sc_ScreenFrame.png, sc_ShipsOff.bmp, sc_ShipsOn.bmp, sc_StarbasesOff.bmp, sc_StarbasesOn.bmp, sc_StarsOff.bmp, sc_StarsOn.bmp, sc_UnlockAll.bmp, sc_VehiclesOff.bmp, sc_VehiclesOn.bmp, tc_Coords.png, tc_ExcludeShip.png, tc_IncludeShip.png, tc_LatLong.png, txConsole_Lower.bmp, wc_Fire.bmp, wc_FirePower.bmp, wc_FirePowerBug.png, wc_HarvestSel.bmp, wc_Tow.bmp, wc_Tractor.bmp

Folder `models/shards/02/data` (1): mConsoleTex.png

## Commodity icons, course and lock overlays, and door and lift panel buttons

These 301 files (807,574 bytes) finish the pictures a design shows or needs. With the next four sections the folder holds 972 images in all, 6,661,207 bytes (about 6.7 MB).

### Commodity icons (291 files, 778,508 bytes)

An item or vehicle spot set to a commodity shows that commodity's icon in the game's designer (`OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:18688-18693, 18852-18857`). The names are the distinct icon paths the official tree's commodity table seeds (`INSERT INTO b_Commodity`, `deploy/server/postgres/schema/initstatic.sql:160-752`), and a test reads them from that file. A commodity with no icon gives the designer no texture, so it leaves the part out.

Folder `client/mail/data` (291): c_AK47.png, c_APC.png, c_Adamantine.png, c_Adamantite.png, c_Air.png, c_Animal.png, c_AnimalMeat.png, c_Antidote.png, c_AntifluxParticles.png, c_Antitoxin.png, c_Arrows.png, c_Atmosphere.png, c_Backpack.png, c_Bandage.png, c_BattleAxe.png, c_BayModule.png, c_BdDesignDisk.png, c_BdDesignDrawing.png, c_Beacon.png, c_Beans.png, c_Beer.png, c_Bicycle.png, c_BlackUniform.png, c_BlankDisk.png, c_BlueBinder.png, c_BlueUniform.png, c_Bolite.png, c_Bomb.png, c_Bone.png, c_BoneKnife.png, c_BorexinoPrecipitate.png, c_Bow.png, c_Brain.png, c_Bread.png, c_BrownUniform.png, c_BurningBarrel.png, c_Candle.png, c_Candy.png, c_CapacitorModule.png, c_CaprisHalter.png, c_Cartridges.png, c_Certificate.png, c_Cheese.png, c_Clamp.png, c_Club.png, c_Coal.png, c_CommandAndControlModule.png, c_CommercialAircraft.png, c_CommercialShip.png, c_Compass.png, c_Computer.png, c_Container.png, c_Crate.png, c_CrudeOil.png, c_CryoHeatSink.png, c_Cryozine.png, c_CrystalJewelry.png, c_Crystals.png, c_DNASample.png, c_DNASampleKit.png, c_DriveModule.png, c_Drum.png, c_Dynamite.png, c_Eggs.png, c_Electricity.png, c_ElectronicPart.png, c_Eludium.png, c_EnergyWeapon.png, c_FTLModule.png, c_FarmMachinery.png, c_Fertilizer.png, c_Fiber.png, c_Fish.png, c_FishMeat.png, c_FittingWrench.png, c_Flag.png, c_Flintlock.png, c_Flomentum.png, c_Flour.png, c_FlowerPotLarge.png, c_FlowerPotSmall.png, c_FrigidAtmosphere.png, c_Fruit.png, c_FuelRod.png, c_Gasoline.png, c_GemJewelry.png, c_Gems.png, c_Gigacell.png, c_Gills.png, c_Gin.png, c_GlueGun.png, c_Gold.png, c_GoldOre.png, c_GoldRing.png, c_GoldUniform.png, c_Grain.png, c_Grapes.png, c_GravCoupling.png, c_GravPack.png, c_GreenBDU.png, c_GreenBinder.png, c_GreenUniform.png, c_GreyBDU.png, c_GreyUniform.png, c_GunPowder.png, c_Hammer.png, c_Hay.png, c_Heart.png, c_HeavyArmsAmmo.png, c_HeavyWeapon.png, c_Helicopter.png, c_Herbs.png, c_Hops.png, c_Hydrogen.png, c_Hydrographics.png, c_Ice.png, c_IceCream.png, c_InfernoAtmosphere.png, c_IoTube.png, c_Ioplasma.png, c_Javelin.png, c_JeansShirt.png, c_KhakiBDU.png, c_Knapsack.png, c_Knife.png, c_Kryomethane.png, c_Lantern.png, c_LaserPistol.png, c_LaserRifle.png, c_Leather.png, c_LeatherBodyArmor.png, c_LeatherClothes.png, c_LeatherHelmet.png, c_LifeSupportModule.png, c_Lumber.png, c_Lumenite.png, c_Lungs.png, c_Mace.png, c_Magma.png, c_Magmex.png, c_Magmium.png, c_MagmiumHeatSink.png, c_MagmiumKnife.png, c_MagmiumPowerArmor.png, c_MagmiumPowerArmorHelmet.png, c_MechanicalPart.png, c_MedKit.png, c_MedicalModule.png, c_Metal.png, c_MetalBodyArmor.png, c_MetalHelmet.png, c_MetalJewelry.png, c_MetallicHydrogen.png, c_Microscope.png, c_Milk.png, c_MineMachinery.png, c_Minerals.png, c_MissileLg.png, c_MissileSm.png, c_MissionDisk.png, c_Money.png, c_MotorBike.png, c_Musket.png, c_Myrasplicer.png, c_Myrathane.png, c_NanopathCalibrator.png, c_NaturalGas.png, c_NavalShip.png, c_Nebulex.png, c_Neutronium.png, c_NitrateExplosive.png, c_Nuts.png, c_OScope.png, c_OfficerLog.png, c_OrangeUniform.png, c_Ore.png, c_Paper.png, c_ParcX.png, c_ParcXUniform.png, c_Pastry.png, c_Patent.png, c_Petrochemicals.png, c_Pharmaceuticals.png, c_Phlogiston.png, c_PictureFrame.png, c_PinkUniform.png, c_Pistol.png, c_PistolAmmo.png, c_Plastic.png, c_PlasticBodyArmor.png, c_PlasticExplosive.png, c_PlasticHelmet.png, c_Pliers.png, c_Plutonium.png, c_Polytaride.png, c_PowerArmor.png, c_PowerArmorHelmet.png, c_PowerPlantModule.png, c_PreonRingA.png, c_PreonRingB.png, c_PreonRingF.png, c_PreonRingG.png, c_PreonRingK.png, c_PreonRingM.png, c_PreonRingO.png, c_PressureTent.png, c_Radioactives.png, c_RedBinder.png, c_RedUniform.png, c_Rifle.png, c_RifleAmmo.png, c_RocketLg.png, c_RocketMotorLg.png, c_RocketMotorSm.png, c_RocketSm.png, c_Rum.png, c_SailBoat.png, c_ScDesignDisk.png, c_ScDesignDrawing.png, c_ScrewDriver.png, c_Seed.png, c_SensorModule.png, c_SewingNeedle.png, c_ShieldModule.png, c_Shotgun.png, c_ShotgunAmmo.png, c_Shovel.png, c_Skull.png, c_SolarArrayModule.png, c_SolderIron.png, c_SpaceFighter.png, c_SpaceFighter2.png, c_SpaceRocket.png, c_Spear.png, c_Spices.png, c_Stomach.png, c_Stone.png, c_StoneAxe.png, c_StoneFirePit.png, c_StoneKnife.png, c_StorageCrystal.png, c_Submarine.png, c_Sugar.png, c_Sunlight.png, c_SupercooledLiquid.png, c_Suv.png, c_Sword.png, c_TachyonPrecipitate.png, c_Tank.png, c_TealUniform.png, c_Tepee.png, c_Tequila.png, c_TesloidDissipator.png, c_Textiles.png, c_ThermoclineBrine.png, c_ThumbDrive.png, c_Tongs.png, c_Torch.png, c_TorqueWrench.png, c_TransporterModule.png, c_TurretModule.png, c_TypeAPreons.png, c_TypeBPreons.png, c_TypeFPreons.png, c_TypeGPreons.png, c_TypeKPreons.png, c_TypeMPreons.png, c_TypeOPreons.png, c_UtilityPouch.png, c_VacSuit.png, c_VacSuitHelmet.png, c_Vegetable.png, c_Vegetation.png, c_Viathol.png, c_Vodka.png, c_Vulcanite.png, c_Vulcium.png, c_VulciumHeatSink.png, c_VulciumKnife.png, c_VulciumPowerArmor.png, c_VulciumPowerArmorHelmet.png, c_Water.png, c_Whiskey.png, c_WhiteUniform.png, c_Wine.png, c_Wood.png, c_WovenBodyArmor.png, c_WovenHelmet.png, c_Wrench.png, c_Xenocarbide.png, c_Zerotrium.png

### Course and lock overlays (6 files, 2,687 bytes)

Drawn in the 3D scene by a design's stations (`OpenShoresMain@ae5f268 src/lib/atom/parts/dpstation.cpp:167-171, 525`, `src/lib/atom/parts/dpstationweapon.cpp:2436-2446`).

Folder `atoms/bundle/data` (6): txBeamStart.png, txLockOn.png, txNavFix.png, txTargetLockOn.png, txTargetLockOnBehind.png, txWaypoint.png

### Door and lift panel buttons (4 files, 26,379 bytes)

The controls the game shows for a design's door and lift panels (`OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:4985-5000`, `src/lib/atom/entities/structures/dabd.cpp:5665-5680`).

Folder `client/scene/bundle/data` (2): ScDoorStd.png, ScLiftButtons.png

Folder `client/scene/shard-01/data` (2): AccessPanel.png, AccessPanelLocked.png

**Where they come from.** They are copied from the official Shores of Hazeron repository at `OpenShoresMain@ae5f268`, from the `data` folders named in the last column. Each name sits in exactly one of them. `LifeSupportStatusIndicators.png` and `ImperiumFlag.png` are in the table above.

**Unchanged.** Each file is a byte-for-byte copy. Nothing has been resized, recompressed or edited. `packages/core-rs/test/api/assets.test.ts` checks this against pinned hashes.

**Terms.** They are licensed for use in Shores of Hazeron ships. `LICENSE` here is the official repository's license file, copied unchanged, and its notice goes with every copy of these images. That license asks for its copyright and permission notice to be kept in all copies, and for a royalty of 5% of the price to Hazeron Freehold LLC only if a fee is charged. Drydock is free, so none is due while that holds.

Together the 972 files take about 6.7 MB (the 28 first about 1.8 MB, the design images of the second group about 3.3 MB, the rest about 1.6 MB).

## The rest of the station panels

These 242 files (272,262 bytes) are what the station panels draw in Preview and the pictures above don't have: the buttons of the navigation, transporter and shield panels, the six shields at each strength, the blips of the scopes, the icons of the ship's systems, the mask of the scopes' screen and the pieces of the helm's head-up display (`OpenShoresMain@063e763 src/lib/atom/parts/dpstation*.cpp`, `src/lib/atom/systems/ausensorblip.cpp`, `src/lib/global/world/dbcommodity.h:1168`, `src/lib/graphics/augleffects.cpp:1164`). The files are unchanged, and the same at OpenShoresMain@ae5f268.

Folder `client/mail/data` (129): BlipAircraftEmpire.png, BlipAircraftEnemy.png, BlipAircraftFriend.png, BlipAircraftNeutral.png, BlipAnimalEmpire.png, BlipAnimalEnemy.png, BlipAnimalFriend.png, BlipAnimalMEmpire.png, BlipAnimalMEnemy.png, BlipAnimalMFriend.png, BlipAnimalMNeutral.png, BlipAnimalMWild.png, BlipAnimalNeutral.png, BlipAnimalWild.png, BlipAnomaly.png, BlipAsteroid.png, BlipBaseEmpire.png, BlipBaseEnemy.png, BlipBaseFriend.png, BlipBaseNeutral.png, BlipBeacon.png, BlipBoatEmpire.png, BlipBoatEnemy.png, BlipBoatFriend.png, BlipBoatNeutral.png, BlipCapitolCityEmpire.png, BlipCapitolCityEnemy.png, BlipCapitolCityFriend.png, BlipCapitolCityNeutral.png, BlipCapitolEmpire.png, BlipCapitolEnemy.png, BlipCapitolFriend.png, BlipCapitolNeutral.png, BlipCitizenEmpire.png, BlipCitizenEnemy.png, BlipCitizenFriend.png, BlipCitizenNeutral.png, BlipCityEmpire.png, BlipCityEnemy.png, BlipCityFriend.png, BlipCityNeutral.png, BlipCrewMateEmpire.png, BlipCrewMateEnemy.png, BlipCrewMateFriend.png, BlipCrewMateNeutral.png, BlipGalaxyCapitolEmpire.png, BlipGalaxyCapitolEnemy.png, BlipGalaxyCapitolFriend.png, BlipGalaxyCapitolNeutral.png, BlipHQEmpire.png, BlipHQEnemy.png, BlipHQFriend.png, BlipHQNeutral.png, BlipMissileEmpire.png, BlipMissileEnemy.png, BlipMissileFriend.png, BlipMissileNeutral.png, BlipPassengerEmpire.png, BlipPassengerEnemy.png, BlipPassengerFriend.png, BlipPassengerNeutral.png, BlipPersonEmpire.png, BlipPersonEnemy.png, BlipPersonFriend.png, BlipPersonNeutral.png, BlipSectorCapitolEmpire.png, BlipSectorCapitolEnemy.png, BlipSectorCapitolFriend.png, BlipSectorCapitolNeutral.png, BlipSpacecraftHullEmpire.png, BlipSpacecraftHullEnemy.png, BlipSpacecraftHullFriend.png, BlipSpacecraftHullNeutral.png, BlipSpaceportEmpire.png, BlipSpaceportEmpireS.png, BlipSpaceportEnemy.png, BlipSpaceportEnemyS.png, BlipSpaceportFriend.png, BlipSpaceportFriendS.png, BlipSpaceportNeutral.png, BlipSpaceportNeutralS.png, BlipSpaceshipEmpire.png, BlipSpaceshipEmpireS.png, BlipSpaceshipEnemy.png, BlipSpaceshipEnemyS.png, BlipSpaceshipFriend.png, BlipSpaceshipFriendS.png, BlipSpaceshipNeutral.png, BlipSpaceshipNeutralS.png, BlipStarshipEmpire.png, BlipStarshipEmpireS.png, BlipStarshipEnemy.png, BlipStarshipEnemyS.png, BlipStarshipFriend.png, BlipStarshipFriendS.png, BlipStarshipNeutral.png, BlipStarshipNeutralS.png, BlipTransporterCityEmpire.png, BlipTransporterCityEnemy.png, BlipTransporterCityFriend.png, BlipTransporterCityNeutral.png, BlipTransporterShipEmpire.png, BlipTransporterShipEnemy.png, BlipTransporterShipFriend.png, BlipTransporterShipNeutral.png, BlipTransporterStationEmpire.png, BlipTransporterStationEnemy.png, BlipTransporterStationFriend.png, BlipTransporterStationNeutral.png, BlipTroopEmpire.png, BlipTroopEnemy.png, BlipTroopFriend.png, BlipTroopNeutral.png, BlipVehicleEmpire.png, BlipVehicleEnemy.png, BlipVehicleFriend.png, BlipVehicleNeutral.png, MsgSolicitFuel.png, ScHull.png, dp_Capacitor.png, dp_CmdConsole.png, dp_LifeSupport.png, dp_ManeuverDrive.png, dp_PowerPlant.png, dp_Sensor.png, dp_Shield.png, dp_TurretTopBottom.png, dp_Weapon.png, dp_WormholeDrive.png

Folder `atoms/bundle/data` (112): FemalePatientMask.png, HudItems.png, MalePatientMask.png, ac_AddRouteToSelect.bmp, ac_AddWaypoint.bmp, ac_AddWaypointAtSelect.bmp, ac_AddWaypointLit.bmp, ac_Blank9x9.bmp, ac_DeleteAllWaypoints.bmp, ac_DeleteWaypointAtSelect.bmp, ac_InsertWaypoint.bmp, ac_InsertWaypointLit.bmp, ac_NamesFull.bmp, ac_NamesOff.bmp, ac_NamesOn.bmp, ac_NeighborsOff.bmp, ac_NeighborsOn.bmp, ac_PanToSelect.bmp, ac_RoutesOnly.bmp, ac_WaypointsAndRoutes.bmp, ac_WaypointsOff.bmp, ac_WaypointsOnly.bmp, ac_WormholesOff.bmp, ac_WormholesOn.bmp, ac_Zoom.bmp, ac_ZoomBug.png, ec_CloakCooling.bmp, ec_CloakOn.bmp, ec_CloakReady.bmp, sc_LifeOff.bmp, sc_LifeOn.bmp, sc_ScreenMask.bmp, tc_EmpireOff.png, tc_EmpireOn.png, tc_EnemyOff.png, tc_EnemyOn.png, tc_FriendOff.png, tc_FriendOn.png, tc_NeutralOff.png, tc_NeutralOn.png, tc_PlanetModeOff.bmp, tc_PlanetModeOn.bmp, tc_SensorModeOff.bmp, tc_SensorModeOn.bmp, tc_TransporterModeOff.bmp, tc_TransporterModeOn.bmp, txShieldBack0.png, txShieldBack1.png, txShieldBack10.png, txShieldBack2.png, txShieldBack3.png, txShieldBack4.png, txShieldBack5.png, txShieldBack6.png, txShieldBack7.png, txShieldBack8.png, txShieldBack9.png, txShieldBottom0.png, txShieldBottom1.png, txShieldBottom10.png, txShieldBottom2.png, txShieldBottom3.png, txShieldBottom4.png, txShieldBottom5.png, txShieldBottom6.png, txShieldBottom7.png, txShieldBottom8.png, txShieldBottom9.png, txShieldFront0.png, txShieldFront1.png, txShieldFront10.png, txShieldFront2.png, txShieldFront3.png, txShieldFront4.png, txShieldFront5.png, txShieldFront6.png, txShieldFront7.png, txShieldFront8.png, txShieldFront9.png, txShieldLeft0.png, txShieldLeft1.png, txShieldLeft10.png, txShieldLeft2.png, txShieldLeft3.png, txShieldLeft4.png, txShieldLeft5.png, txShieldLeft6.png, txShieldLeft7.png, txShieldLeft8.png, txShieldLeft9.png, txShieldRight0.png, txShieldRight1.png, txShieldRight10.png, txShieldRight2.png, txShieldRight3.png, txShieldRight4.png, txShieldRight5.png, txShieldRight6.png, txShieldRight7.png, txShieldRight8.png, txShieldRight9.png, txShieldTop0.png, txShieldTop1.png, txShieldTop10.png, txShieldTop2.png, txShieldTop3.png, txShieldTop4.png, txShieldTop5.png, txShieldTop6.png, txShieldTop7.png, txShieldTop8.png, txShieldTop9.png

Folder `client/scene/bundle/data` (1): ScLandingSystem.png

## The world a ship flies in

These 2 files (353,968 bytes) are for flying in Preview: the ripples on the sea, and the specks of rock that show a ship's speed in space (`OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:7525-7527`, `src/lib/atom/entities/units/daunit.cpp:1722`). They are unchanged copies too.

Folder `atoms/bundle/data` (1): N_Water.png

Folder `client/mail/data` (1): Asteroid.png

## A fight in Preview

These 19 files (178,847 bytes) show what is fired in Preview: the ten beams, the flash at a gun's mouth, the sprites of bursts, and smoke (`OpenShoresMain@063e763 src/lib/atom/core/aueffect.cpp:363-431, 893-985`, `src/lib/atom/entities/units/daunit.cpp:1282-1411`). They are unchanged copies too.

Folder `atoms/bundle/data` (19): BeamBludgeon.png, BeamCold.png, BeamCrush.png, BeamElectric.png, BeamHeat.png, BeamPierce.png, BeamRadiation.png, BeamSlash.png, BeamSonic.png, BeamStun.png, MuzzleFlash.png, SnowFlake.png, acidsprite.png, diseasesprite.png, electricsprite.png, poisonsprite.png, radiationsprite.png, smoketransparent.png, sonicsprite.png

## The buttons at the right edge of Preview

These 7 files (3,594 bytes) are the icons of the buttons that change what a command seat shows and the lights of a room, in Preview (`OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:4685-4709, 4754`). `dp_CmdConsole.png`, which goes with them, is with the station panels above. They are unchanged copies too, and the same at OpenShoresMain@ae5f268.

Folder `client/mail/data` (7): Light.png, dp_EngineerConsole.png, dp_FireControlConsole.png, dp_NavConsole.png, dp_PilotConsole.png, dp_SensorConsole.png, dp_ShieldConsole.png
