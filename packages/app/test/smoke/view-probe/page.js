// SPDX-License-Identifier: MIT
// The view probe page's script (page.html): counts animation frames in window.frames_ and keeps each keydown, with its
// modifiers, in window.keys_ ("Tab+ctrl"). Read by view-probe.smoke.test.ts through webContents.executeJavaScript.
window.frames_ = 0;
window.keys_ = [];
const tick = () => {
  window.frames_ += 1;
  requestAnimationFrame(tick);
};
requestAnimationFrame(tick);
addEventListener('keydown', (e) => {
  const mods = [e.ctrlKey && 'ctrl', e.shiftKey && 'shift', e.altKey && 'alt', e.metaKey && 'meta'].filter(Boolean);
  window.keys_.push([e.key, ...mods].join('+'));
});
addEventListener('DOMContentLoaded', () => {
  document.getElementById('name').textContent = new URLSearchParams(location.search).get('v') ?? '';
});
