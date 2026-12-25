// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** The values UpdateCalculatedValues sets, in the units the game keeps them in (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.h:89-114). */
export interface CalculatedValues {
    /** kg, rounded (m_MassEquipmentKg). */
    massEquipmentKg: number;
    /** kg, rounded (m_MassFuelKg). */
    massFuelKg: number;
    /** kg, rounded (m_MassHullKg). */
    massHullKg: number;
    /** kg: the sum of the three masses (m_MassKg). */
    massKg: number;
    /** ft/s² (m_Acceleration). */
    acceleration: number;
    /** ft/s² at full vertical throttle (m_AccelerationVert). */
    accelerationVert: number;
    /** Power units (m_CapacitorMax). */
    capacitorMax: number;
    /** Cubic feet of FTL drive needed to engage (m_FTLDriveUnitsToEngage). */
    ftlDriveUnitsToEngage: number;
    /** ft³ of fuel per real second (m_FuelBurnRate). */
    fuelBurnRate: number;
    /** Commodity units (m_FuelCapacity, quint32). */
    fuelCapacity: number;
    /** Commodity units (m_HoldCapacity, quint32). */
    holdCapacity: number;
    /** Power units per real second (m_HoldPowerNoShields). */
    holdPowerNoShields: number;
    /** Power units per real second (m_HoldPowerWithShields). */
    holdPowerWithShields: number;
    /** Power units per real second (m_IdlePowerNoShields). */
    idlePowerNoShields: number;
    /** Power units per real second (m_IdlePowerWithShields). */
    idlePowerWithShields: number;
    /** Extra m³ of life support needed, rounded; 0 when enough (m_LifeSupportNeeded). */
    lifeSupportNeeded: number;
    /** ft³ of fuel per real second (m_ManeuverFuelRate). */
    maneuverFuelRate: number;
    /** ft (m_SensorRange). */
    sensorRange: number;
    /** rad/s (m_TurnRate). */
    turnRate: number;
    /**
     * Names of the values above that couldn't be computed: the ones that depend on the hull volume when it isn't
     * computed (ShipReport.hullVolumeNotComputed: a hull past the game's size limit); otherwise none.
     */
    notComputed: string[];
}
