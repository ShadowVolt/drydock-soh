// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/**
 * The four pieces of a turret Drydock moves on their own (Drydock's own editing rule, Systems S2 Task 1c; the game's
 * designer moves a turret only whole). Each stored field belongs to the piece the game moves or reads it with in play:
 * - 'base': the Base shape, m_BaseAxis, m_BasePivot and the base's limits. The ship draws state Base by
 *   TurretBaseMatrix, a turn about m_BaseAxis through m_BasePivot (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21383-21389,
 *   OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:3946-3964 and OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:13984-14006);
 * - 'gun': the Gun shape and its firing and reloading frames, m_GunAxis, m_GunPivot, the gun's limits, m_GunEmitLoc,
 *   m_GunEmitVec and m_GunSightLoc. The ship draws the turret's current gun state by TurretGunMatrix
 *   (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21391-21399, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:3998-4040 and
 *   OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:14008-14031), and STATES lists GunFire1 to GunReload10 as frames of the gun
 *   (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:10018-10043). The sight and the muzzle are carried by the same two turns
 *   (TurretSightMatrix and TurretMuzzleMatrix, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21401-21466), so they ride on the gun.
 *   The gun's pivot ties the gun to the base, and the gun owns it: TurretGunMatrix is T(basePivot) R(base)
 *   T(gunPivot - basePivot) R(gun) T(-gunPivot), the base's turn about its own pivot after the gun's turn about
 *   m_GunPivot, so m_GunPivot is only the gun's hinge, and the base carries it wherever it lies;
 * - 'screen': the GunnerScreen shape. The ship draws it with its own texture and neither turn
 *   (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:3966-3995), and OperatorStation reads only its extents
 *   (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21320-21374);
 * - 'gunner': m_GunnerLocation and m_GunnerFacing, the gunner's place and where they look (OperatorStation, the same
 *   lines). m_GunnerPosition (how they sit or stand) stays as stored.
 * A facing or sight the file doesn't store reads as the gunner's place or the muzzle (AuScTurret::operator<<,
 * OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20804-20836), which belong to the same piece, so it stays unstored and still reads right.
 */
export type TurretPiece = 'base' | 'gun' | 'screen' | 'gunner';
