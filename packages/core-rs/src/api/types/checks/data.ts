// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

export declare const SYS: {
    readonly CommandAndControl: 0;
    readonly Fuel: 1;
    readonly ManeuverDrive: 2;
    readonly Hold: 3;
    readonly Hull: 4;
    readonly VehicleLaunch: 5;
    readonly LifeSupport: 6;
    readonly PowerPlant: 7;
    readonly Sensor: 8;
    readonly Shield: 9;
    readonly SurgeryUnit: 10;
    readonly Transporter: 11;
    readonly Turret: 12;
    readonly Weapon: 13;
    readonly FTLDrive: 14;
    readonly Capacitor: 15;
    readonly VehicleLanding: 16;
    readonly Count: 17;
};

export type ScSystem = (typeof SYS)[keyof typeof SYS];
