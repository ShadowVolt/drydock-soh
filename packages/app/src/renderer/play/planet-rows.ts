// SPDX-License-Identifier: MIT
// How the planets are drawn, to choose on the bar and before the start: the same two settings as in Preferences.
import type { CloudChoice, PlanetChoice, Settings } from '../../shared/ipc';

export const CLOUDS: readonly CloudChoice[] = Object.freeze(['old', 'new']);
export const PLANETS: readonly PlanetChoice[] = Object.freeze(['auto', 'full', 'medium', 'simple']);

export type PlanetsPatch = Partial<Pick<Settings, 'previewPlanets' | 'previewClouds'>>;
