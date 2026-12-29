// SPDX-License-Identifier: MIT
// The icons of Interior's shelf, drawn for Drydock on a 16 px grid with a 1.5 px stroke, as the app's own icons are (icons/index.ts).
const BODY = {
  block: '<path d="M2.5 5 8 2.5 13.5 5v6L8 13.5 2.5 11z"/><path d="M2.5 5 8 7.5 13.5 5M8 7.5v6"/>',
  round: '<ellipse cx="8" cy="4.5" rx="5.5" ry="2"/><path d="M2.5 4.5v7c0 1.1 2.5 2 5.5 2s5.5-.9 5.5-2v-7"/>',
  dome: '<path d="M2.5 11.5a5.5 8 0 0 1 11 0"/><ellipse cx="8" cy="11.5" rx="5.5" ry="2"/>',
  ball: '<circle cx="8" cy="8" r="5.5"/><path d="M2.5 8c0 1.1 2.5 2 5.5 2s5.5-.9 5.5-2"/>',
  hull: '<path d="M2 8c2.5-4 9.5-4.5 12 0-2.5 4.5-9.5 4-12 0z"/><path d="M5 8c1.5-1.7 4.5-1.7 6 0-1.5 1.7-4.5 1.7-6 0z" stroke-dasharray="1.5 1.5"/>',
  outline: '<path d="M3 3h10v6H9v4H3z" stroke-dasharray="2.5 2"/>',
  platform: '<path d="M2 8.5 8 6l6 2.5L8 11z"/><path d="M2 8.5v2L8 13l6-2.5v-2M8 11v2"/>',
  wholeFloor: '<ellipse cx="8" cy="8" rx="6" ry="5.5"/><path d="M2 8c1.5 1.6 3.5 2.4 6 2.4S12.5 9.6 14 8"/>',
  shape: '<path d="M2.5 13.5V6L8 2.5 13.5 6v7.5z"/><circle cx="8" cy="9" r="1.5"/>',
  entrance: '<path d="M9 2.5h4.5v11H9"/><path d="M2 8h7M6.5 5.5 9 8l-2.5 2.5"/>',
  door: '<path d="M4 13.5v-11h8v11M2 13.5h12M9.5 8v.5"/>',
  opening: '<path d="M2 13.5h2.5v-9a2 2 0 0 1 2-2h3a2 2 0 0 1 2 2v9H14"/>',
  window: '<rect x="2.5" y="3.5" width="11" height="9" rx="1"/><path d="M8 3.5v9M2.5 8h11"/>',
  corridor: '<path d="M2 5h5.5v8.5M2 9h1.5v4.5M11.5 13.5V2.5M7.5 5V2.5"/>',
  stairs: '<path d="M2 13.5h3v-3h3v-3h3v-3h3"/>',
  ladder: '<path d="M5 2v12M11 2v12M5 5h6M5 8h6M5 11h6"/>',
  ramp: '<path d="M2 13 14 4.5V13z"/>',
  lift: '<rect x="3.5" y="2" width="9" height="12" rx="1"/><path d="M6 6.5 8 4.5l2 2M6 9.5l2 2 2-2"/>',
  snap: '<path d="M4 2.5v5a4 4 0 0 0 8 0v-5M2.5 5h3M10.5 5h3"/>',
  station: '<rect x="2.5" y="2.5" width="11" height="6" rx="1"/><path d="M3 13.5 4.5 11h7l1.5 2.5zM8 8.5V11"/>',
  // Working places, a sign for what is worked there.
  helm: '<circle cx="8" cy="8" r="5.5"/><circle cx="8" cy="8" r="1.5"/><path d="M8 2.5v4M3.3 10.8l3.4-2M12.7 10.8l-3.4-2"/>',
  navigator: '<circle cx="8" cy="8" r="5.5"/><path d="m10.5 5.5-1.5 3.5-3.5 1.5L7 7z"/>',
  engineer: '<path d="M13 4.5a3 3 0 0 1-4 3.7L4.6 12.6a1.3 1.3 0 0 1-1.9-1.9L7.3 6.5a3 3 0 0 1 3.7-4L9.3 4.3l2 2z"/>',
  fireControl: '<circle cx="8" cy="8" r="4.5"/><path d="M8 1.5v4M8 10.5v4M1.5 8h4M10.5 8h4"/>',
  sensor: '<path d="M8 8.5V14M5 14h6M5.5 8.5a3.5 3.5 0 0 1 0-5M10.5 8.5a3.5 3.5 0 0 0 0-5M3.3 10.5a6.5 6.5 0 0 1 0-9M12.7 10.5a6.5 6.5 0 0 0 0-9"/><circle cx="8" cy="6" r="1"/>',
  shield: '<path d="M8 2 3 4v4c0 3 2 5 5 6 3-1 5-3 5-6V4z"/>',
  medic: '<path d="M6 2.5h4V6h3.5v4H10v3.5H6V10H2.5V6H6z"/>',
  transporter: '<circle cx="8" cy="4" r="1.5"/><path d="M8 5.5v4M4 2v9M12 2v9"/><ellipse cx="8" cy="12.5" rx="5" ry="1.5"/>',
  command: '<path d="m8 2.5 1.7 3.5 3.8.5-2.8 2.6.7 3.9L8 11.2 4.6 13l.7-3.9L2.5 6.5 6.3 6z"/>',
  powerRelay: '<path d="M9 1.5 4 9h3.5L7 14.5 12 7H8.5z"/>',
  screen: '<rect x="2" y="3" width="12" height="8" rx="1"/><path d="M4.5 8.5 7 6l2 1.5L11.5 5M6 13.5h4"/>',
  seat: '<path d="M5 2.5v6.5h6v4.5M5 9v4.5M5 9l-.5-6.5"/>',
  berth: '<path d="M2 4v9.5M2 11h12v2.5M14 11V8.5H6V11"/><circle cx="4" cy="8.5" r="1"/>',
  post: '<circle cx="8" cy="4" r="1.75"/><path d="M8 5.75v4M5.5 13.5 8 9.75l2.5 3.75M5.25 7.5h5.5"/>',
  pads: '<ellipse cx="8" cy="11" rx="5.5" ry="2.5"/><path d="M5 8V2.5M8 7V2M11 8V2.5"/>',
  storage: '<rect x="2.5" y="4.5" width="11" height="9" rx="1"/><path d="M2.5 7.5h11M7 10h2M4.5 4.5v-2h7v2"/>',
  hangar: '<path d="M2 13.5V7l6-4 6 4v6.5M4.5 13.5V9h7v4.5M4.5 11.25h7"/>',
  launcher: '<path d="M2.5 13.5 7 9M7.5 5.5 12 2.5l1.5 1.5-3 4.5-2.5.5-1-1z"/><path d="M2 9.5h2.5M6.5 14v-2.5"/>',
  runway: '<path d="M5.5 2.5 2.5 13.5M10.5 2.5l3 11M8 3v2M8 7v2M8 11v2.5"/>',
  parking: '<rect x="2.5" y="2.5" width="11" height="11" rx="1.5"/><path d="M6.5 11.5v-7h2a2 2 0 0 1 0 4h-2"/>',
  furniture: '<path d="M2.5 6.5h11M4 6.5v7M12 6.5v7M4 10h8M6 6.5v-3h4v3"/>',
  add: '<path d="M7 2.5 2 5v5.5L7 13V7.5M2 5l5 2.5L12 5 7 2.5M12 5v2M12 9.5v5M9.5 12h5"/>',
  prop: '<path d="M6 2.5h4M6.5 2.5V5L4 8.5v3a2 2 0 0 0 2 2h4a2 2 0 0 0 2-2v-3L9.5 5V2.5M4 9.5h8"/>',
  import: '<path d="M8 2v7.5M5 6.5l3 3 3-3M2.5 10.5v3h11v-3"/>',
  mods: '<rect x="2" y="2" width="5" height="5" rx="1"/><rect x="9" y="2" width="5" height="5" rx="1"/><rect x="2" y="9" width="5" height="5" rx="1"/><path d="M11.5 9v5M9 11.5h5"/>',
  paths: '<circle cx="3.5" cy="12.5" r="1.5"/><circle cx="8" cy="7" r="1.5"/><circle cx="12.5" cy="3.5" r="1.5"/><circle cx="12.5" cy="12" r="1.5"/><path d="m4.5 11.3 2.5-3M9.3 6l2-1.6M9 8.2l2.4 2.7"/>',
  route: '<circle cx="3.5" cy="12.5" r="1.5"/><path d="M5 12.5h4a2.25 2.25 0 0 0 0-4.5H7a2.25 2.25 0 0 1 0-4.5h6M11 1.5l2 2-2 2"/>',
} as const;
export type ShelfIcon = keyof typeof BODY;

export function shelfIcon(name: ShelfIcon): Element {
  const t = document.createElement('template');
  t.innerHTML = `<svg xmlns="http://www.w3.org/2000/svg" class="i" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${BODY[name]}</svg>`;
  return t.content.firstElementChild!;
}
