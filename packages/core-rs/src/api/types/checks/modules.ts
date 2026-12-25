// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { ScSystem } from './data';

/**
 * Where a design holds the module: one of the six in its properties (OpenShoresMain@063e763
 * src/lib/data/designs/auscmodules.h:23-28), on a station or console part, or on a turret
 * (AuScPart::ModuleSystem, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:330-353).
 */
export type ModuleSlot = 'cnc' | 'hull' | 'lifeSupport' | 'maneuverDrive' | 'powerPlant' | 'capacitor' | 'station' | 'turret';

/**
 * A rule only some modules follow:
 * - solar-off-while-ftl-hot: no output while an FTL drive is hot (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:4120-4123)
 * - rocket-burns-fuel: burns hydrogen and takes no power (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:4504-4529)
 * - shield-kinetic, shield-energy, shield-cloaking: the damage types the shield is weaker against, and the cloak
 *   (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2658-2678,
 *   OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:20076-20079)
 */
export type ModuleRule = 'solar-off-while-ftl-hot' | 'rocket-burns-fuel' | 'shield-kinetic' | 'shield-energy' | 'shield-cloaking';

export interface ModuleInfo {
    /** The game's commodity id. */
    readonly cid: number;
    /** The game's commodity name. */
    readonly name: string;
    readonly system: ScSystem;
    readonly slot: ModuleSlot;
    /**
     * A hull's armor figures at quality boost 1, Contact plus Generic as the report adds them (OpenShoresMain@063e763
     * src/lib/data/designs/auscreport.cpp:1854-1855), and its factor in HullHitPointsPerUnit, a C++ float
     * (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:3905-3927): widen it with Math.fround before use.
     */
    readonly hull?: {
        readonly absorb: number;
        readonly block: number;
        readonly hitFactor: number;
    };
    /**
     * An FTL drive's type and its highest setting, as maxCapacitorFTLSetting counts: a warp drive's setting 0 is warp
     * factor 1; a wormhole drive's 0, 1 and 2 add the positive, negative and neutral polarities.
     */
    readonly ftl?: {
        readonly kind: 'warp' | 'wormhole';
        readonly max: number;
    };
    /**
     * What the module's own performance grows with. Mass, hit points and power draw aren't counted: they follow the
     * volume of every system that has them. An FTL drive needs a least volume to engage, and gains nothing past it.
     */
    readonly scales: readonly ('quality' | 'volume' | 'pads')[];
    readonly rules: readonly ModuleRule[];
}
