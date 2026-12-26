// SPDX-License-Identifier: MIT AND ISC
// The app's icons as SVG strings, drawn with currentColor so they take the text colour around them (look brief §7).
// The general ones are Lucide's (ISC, tag 1.89.0; seven of them come through Feather, under MIT), copied from its
// icons/*.svg on a 24-unit grid with only the line breaks changed; LICENSE-lucide.txt beside this file holds both
// licences. Drydock's own (the select modes, the transform tools, loft, symmetry, the display modes) are drawn on a 16 px grid with a
// 1.5 px stroke and are MIT like the app. icon() makes the element and draws both kinds at 16 px with a 1.5 px stroke.

/** Lucide's, by their file names. `trash` is Lucide 1.89.0's trash.svg, which took over trash-2 (now its alias). */
const LUCIDE = {
  'save': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"/> <path d="M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7"/> <path d="M7 3v4a1 1 0 0 0 1 1h7"/> </svg>',
  'folder-open': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"/> </svg>',
  'eye': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0"/> <circle cx="12" cy="12" r="3"/> </svg>',
  'eye-off': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.8 10.8 0 0 1-1.444 2.49"/> <path d="M14.084 14.158a3 3 0 0 1-4.242-4.242"/> <path d="M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143"/> <path d="m2 2 20 20"/> </svg>',
  'lock': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <rect width="18" height="11" x="3" y="11" rx="2" ry="2"/> <path d="M7 11V7a5 5 0 0 1 10 0v4"/> </svg>',
  'lock-open': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <rect width="18" height="11" x="3" y="11" rx="2" ry="2"/> <path d="M7 11V7a5 5 0 0 1 9.9-1"/> </svg>',
  'chevron-right': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="m9 18 6-6-6-6"/> </svg>',
  'chevron-down': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="m6 9 6 6 6-6"/> </svg>',
  'undo-2': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M9 14 4 9l5-5"/> <path d="M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5 5.5 5.5 0 0 1-5.5 5.5H11"/> </svg>',
  'redo-2': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="m15 14 5-5-5-5"/> <path d="M20 9H9.5A5.5 5.5 0 0 0 4 14.5 5.5 5.5 0 0 0 9.5 20H13"/> </svg>',
  'plus': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M5 12h14"/> <path d="M12 5v14"/> </svg>',
  'trash': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M10 11v6"/> <path d="M14 11v6"/> <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/> <path d="M3 6h18"/> <path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/> </svg>',
  'image': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <rect width="18" height="18" x="3" y="3" rx="2" ry="2"/> <circle cx="9" cy="9" r="2"/> <path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"/> </svg>',
  'ruler': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M21.3 15.3a2.4 2.4 0 0 1 0 3.4l-2.6 2.6a2.4 2.4 0 0 1-3.4 0L2.7 8.7a2.41 2.41 0 0 1 0-3.4l2.6-2.6a2.41 2.41 0 0 1 3.4 0Z"/> <path d="m14.5 12.5 2-2"/> <path d="m11.5 9.5 2-2"/> <path d="m8.5 6.5 2-2"/> <path d="m17.5 15.5 2-2"/> </svg>',
  'x': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M18 6 6 18"/> <path d="m6 6 12 12"/> </svg>',
  'grid-2x2': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M12 3v18"/> <path d="M3 12h18"/> <rect x="3" y="3" width="18" height="18" rx="2"/> </svg>',
  'slice': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M11 16.586V19a1 1 0 0 1-1 1H2L18.37 3.63a1 1 0 1 1 3 3l-9.663 9.663a1 1 0 0 1-1.414 0L8 14"/> </svg>',
  'scissors': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <circle cx="6" cy="6" r="3"/> <path d="M8.12 8.12 12 12"/> <path d="M20 4 8.12 15.88"/> <circle cx="6" cy="18" r="3"/> <path d="M14.8 14.8 20 20"/> </svg>',
  'layers': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83z"/> <path d="M2 12a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 12"/> <path d="M2 17a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 17"/> </svg>',
  'columns-2': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <rect width="18" height="18" x="3" y="3" rx="2"/> <path d="M12 3v18"/> </svg>',
  'arrow-up-from-line': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="m18 9-6-6-6 6"/> <path d="M12 3v14"/> <path d="M5 21h14"/> </svg>',
  'square-square': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <rect x="3" y="3" width="18" height="18" rx="2"/> <rect x="8" y="8" width="8" height="8" rx="1"/> </svg>',
  'square-round-corner': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M21 11a8 8 0 0 0-8-8"/> <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/> </svg>',
  'cylinder': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <ellipse cx="12" cy="5" rx="9" ry="3"/> <path d="M3 5v14a9 3 0 0 0 18 0V5"/> </svg>',
  'triangle-dashed': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M10.17 4.193a2 2 0 0 1 3.666.013"/> <path d="M14 21h2"/> <path d="m15.874 7.743 1 1.732"/> <path d="m18.849 12.952 1 1.732"/> <path d="M21.824 18.18a2 2 0 0 1-1.835 2.824"/> <path d="M4.024 21a2 2 0 0 1-1.839-2.839"/> <path d="m5.136 12.952-1 1.732"/> <path d="M8 21h2"/> <path d="m8.102 7.743-1 1.732"/> </svg>',
  'box': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z"/> <path d="m3.3 7 8.7 5 8.7-5"/> <path d="M12 22V12"/> </svg>',
  'spline': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <circle cx="19" cy="5" r="2"/> <circle cx="5" cy="19" r="2"/> <path d="M5 17A12 12 0 0 1 17 5"/> </svg>',
  'copy': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <rect width="14" height="14" x="8" y="8" rx="2" ry="2"/> <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/> </svg>',
  'square-axis-dashed-vertical': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M12 14v2"/> <path d="M12 20v2"/> <path d="M12 2v2"/> <path d="M12 8v2"/> <path d="M16 3h3a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-3"/> <path d="M8 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h3"/> </svg>',
  'squircle': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M12 3c7.2 0 9 1.8 9 9s-1.8 9-9 9-9-1.8-9-9 1.8-9 9-9"/> </svg>',
  'pencil': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/> <path d="m15 5 4 4"/> </svg>',
  'eraser': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M21 21H8a2 2 0 0 1-1.42-.587l-3.994-3.999a2 2 0 0 1 0-2.828l10-10a2 2 0 0 1 2.829 0l5.999 6a2 2 0 0 1 0 2.828L12.834 21"/> <path d="m5.082 11.09 8.828 8.828"/> </svg>',
  'pipette': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="m12 9-8.414 8.414A2 2 0 0 0 3 18.828v1.344a2 2 0 0 1-.586 1.414A2 2 0 0 1 3.828 21h1.344a2 2 0 0 0 1.414-.586L15 12"/> <path d="m18 9 .4.4a1 1 0 1 1-3 3l-3.8-3.8a1 1 0 1 1 3-3l.4.4 3.4-3.4a1 1 0 1 1 3 3z"/> <path d="m2 22 .414-.414"/> </svg>',
  'search': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="m21 21-4.34-4.34"/> <circle cx="11" cy="11" r="8"/> </svg>',
  'settings': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915"/> <circle cx="12" cy="12" r="3"/> </svg>',
  'hand': '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"> <path d="M18 11V6a2 2 0 0 0-2-2 2 2 0 0 0-2 2"/> <path d="M14 10V4a2 2 0 0 0-2-2 2 2 0 0 0-2 2v2"/> <path d="M10 10.5V6a2 2 0 0 0-2-2 2 2 0 0 0-2 2v8"/> <path d="M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15"/> </svg>',
} as const;

const own = (body: string): string =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">${body}</svg>`;

/** Drydock's own. */
const OWN = {
  'select': own('<path d="M3 2.5 12.5 8 8 9 6.5 13.5z"/>'),
  'move': own('<path d="M8 2v12M2 8h12M6 4l2-2 2 2M6 12l2 2 2-2M4 6 2 8l2 2M12 6l2 2-2 2"/>'),
  'rotate': own('<path d="M13 8a5 5 0 1 1-1.8-3.8M13 2.5v3h-3"/>'),
  'scale': own('<rect x="2.5" y="6.5" width="7" height="7"/><path d="M9.5 6.5 13.5 2.5M10 2.5h3.5V6"/>'),
  'point-select': own('<circle cx="8" cy="8" r="2"/><path d="M8 2v3M8 11v3M2 8h3M11 8h3"/>'),
  'edge-select': own('<circle cx="3.5" cy="12.5" r="1.5"/><circle cx="12.5" cy="3.5" r="1.5"/><path d="M4.6 11.4 11.4 4.6"/>'),
  'face-select': own('<path d="M3 11 6 4h7l-3 7z"/>'),
  // A hull from its cross-sections, seen from the side: three rings along a level line, small, large and small, and
  // the two curves over and under them that the loft runs along.
  'loft': own('<ellipse cx="2.5" cy="8" rx="1" ry="2"/><ellipse cx="8" cy="8" rx="1.5" ry="4"/><ellipse cx="13.5" cy="8" rx="1" ry="2"/><path d="M2.5 6C4.5 3.5 11.5 3.5 13.5 6"/><path d="M2.5 10C4.5 12.5 11.5 12.5 13.5 10"/>'),
  'symmetry': own('<path d="M8 2v12" stroke-dasharray="2 2"/><path d="M6 4 2.5 8 6 12zM10 4l3.5 4-3.5 4z"/>'),
  // Play and Pause for the Surface header's effects button: a triangle and two bars.
  'play': own('<path d="M4.5 2.5v11l9-5.5z"/>'),
  'pause': own('<path d="M5 2.5v11M11 2.5v11"/>'),
  // The display modes. Wireframe: a box drawn as its edges alone, the far ones too.
  'as-in-game': own('<path d="M2 11.5h12M3.5 11.5 5 6h6l1.5 5.5"/><path d="M8 1.5v2M3.6 3.1l1.2 1.4M12.4 3.1l-1.2 1.4"/>'),
  // Form: a box of three plain sides, the ones the light falls on less filled than the others.
  'form': own('<path d="M2.5 5 8 2l5.5 3v6L8 14l-5.5-3z"/><path d="M2.5 5 8 8l5.5-3M8 8v6"/><path d="M8 10.5l5.5-3M8 12.8l5.5-3"/>'),
  'wireframe': own('<path d="M2.5 5 8 2l5.5 3v6L8 14l-5.5-3z"/><path d="M2.5 5 8 8l5.5-3M8 8v6"/><path d="M2.5 11 8 8l5.5 3" stroke-dasharray="1.5 1.5"/>'),
  // X-Ray: a square seen through the one in front of it, the hidden corner dashed.
  'xray': own('<path d="M10.5 5.5V2.5h-8v8h3"/><rect x="5.5" y="5.5" width="8" height="8"/><path d="M10.5 5.5v5h-5" stroke-dasharray="1.5 1.5"/>'),
  // The knife: a blade over the line it cuts.
  'knife': own('<path d="M3 10.5 10.5 3a1.8 1.8 0 0 1 2.5 2.5L7.5 11z"/><path d="M2.5 13.5h2M7 13.5h2M11.5 13.5h2"/>'),
  // Lens: a lamp's dome on its base, and the light over it.
  'lens': own('<path d="M3.5 11.5a4.5 4.5 0 0 1 9 0zM2 14h12M8 4.5v-2.5M3.8 6 2.3 4.5M12.2 6l1.5-1.5"/>'),
  // Add Fill: a paint can, tipped, and a drop.
  'fill': own('<path d="M6.5 2 12.5 8 7.9 12.6a1 1 0 0 1-1.4 0L2.9 9a1 1 0 0 1 0-1.4L7.5 3M2.6 8.3h9.6"/><path d="M13.6 10.5c.6.9.9 1.4.9 1.9a.9.9 0 0 1-1.8 0c0-.5.3-1 .9-1.9z"/>'),
  // A person, for standing in a room: a head, arms out, legs.
  'person': own('<circle cx="8" cy="3.5" r="1.75"/><path d="M8 5.25v4.5M4.75 7h6.5M5.5 14 8 9.75 10.5 14"/>'),
  // More: three dots in a line, for a row's menu.
  'more': own('<circle cx="3.5" cy="8" r="0.5"/><circle cx="8" cy="8" r="0.5"/><circle cx="12.5" cy="8" r="0.5"/>'),
  // Smooth by angle: a dome on a sharp base.
  'smooth-angle': own('<path d="M2.5 13.5V9a5.5 5.5 0 0 1 11 0v4.5z"/>'),
  // Face orientation: a face with its normal standing out of the side the game draws.
  'face-orientation': own('<path d="M2.5 13.5 5 8h8.5L11 13.5z"/><path d="M8.5 10.5V2M6.5 4l2-2 2 2"/>'),
  // Conform to surface: a curved surface below with a sheet pressing down onto it.
  'conform': own('<path d="M2 12.5c3-3 9-3 12 0"/><path d="M4 6.5c2.5-2 5.5-2 8 0"/><path d="M8 2v6.5M6 6.5 8 8.5l2-2"/>'),
} as const;

export const ICONS = { ...LUCIDE, ...OWN } as const;
export type IconName = keyof typeof ICONS;
/** The names that come from Lucide, for the licence's sake. */
export const LUCIDE_ICONS = Object.keys(LUCIDE) as readonly (keyof typeof LUCIDE)[];

/** The stroke a 24-unit Lucide icon needs to draw 1.5 px wide at 16 px, as our own do. */
const LUCIDE_STROKE = String((1.5 * 24) / 16);

/** Icon `name` as an element, 16 px, in the current text colour, hidden from screen readers (its button names it). */
export function icon(name: IconName): SVGSVGElement {
  const t = document.createElement('template');
  t.innerHTML = ICONS[name];
  const svg = t.content.firstElementChild as SVGSVGElement;
  svg.setAttribute('class', 'i');
  svg.setAttribute('width', '16');
  svg.setAttribute('height', '16');
  svg.setAttribute('aria-hidden', 'true');
  if (svg.getAttribute('viewBox') === '0 0 24 24') svg.setAttribute('stroke-width', LUCIDE_STROKE);
  return svg;
}
