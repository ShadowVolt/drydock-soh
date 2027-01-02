# App problems

## No 3D view

Your graphics driver is missing features Drydock needs. Install the latest driver from your graphics card manufacturer. Until then, you can still open and save files normally.

## Slow window

- Close tabs you do not need. Each tab uses roughly as much memory as a separate window.
- Turn off **As in Game** while modeling.

## Slow Preview

Under **Edit › Preferences… › View**, set **Clouds in Preview** to **Old** (instead of **New**) and **Planets in Preview** to **Medium** or **Simple** (instead of **Automatic** or **Full**). You can also adjust both settings while Preview is running.

## Dead keys

- **Text field focused:** Keyboard input goes to the active field until you click back into the viewport.
- **Active tool or running transform:** Press **Esc** to cancel it.
- **Wrong mode:** Many shortcuts work only in edit mode or only outside it. Press **Tab** to switch modes.
- **Changed shortcut:** Search for the command under **Edit › Preferences… › Input** and click **Reset**.

On a trackpad, turn on **Emulate 3-button mouse** under **Edit › Preferences… › Input** so **Alt**-drag orbits the view.

## Failed update

Try **Help › Check for Updates…** again later. If it still fails, download and install the latest release over your existing copy. Zip and tar.gz archives cannot update themselves.

## Linux start

- **Wayland (native):** Drydock enables Electron Ozone auto-detection (`--ozone-platform-hint=auto`) and `WaylandWindowDecorations` on Linux unless overridden by `--ozone-platform`, `--ozone-platform-hint`, or `ELECTRON_OZONE_PLATFORM_HINT`. Windows map before maximizing, AppImage environment variables are stripped when launching OpenShores, and Preview falls back cleanly from unadjusted-movement pointer lock when rejected.
- **XWayland fallback:** If your Wayland compositor lacks pointer-constraint support for OpenShores, turn on **Use XWayland (X11)** under **Tools › Mods… › Advanced › Linux Display** (sets `QT_QPA_PLATFORM=xcb`). On compositors that support pointer constraints, `drydock-client` enables native Wayland mouse-look by default (`wayland-mouse-look`).
- **AppImage:** Uses the static FUSE 3 AppImage runtime (no `libfuse2` required on Ubuntu 24.04+). If FUSE is unavailable in your environment, launch with `--appimage-extract-and-run`.
- **tar.gz on Ubuntu 24.04:** Use the AppImage, or launch `./drydock --no-sandbox`.

## Mods and Play with Mods

- **OpenShores not found:** Open **Tools › Mods…** and click **Browse…** next to **Play with Mods** to select your OpenShores executable if it is outside the default install path (Linux checks `bin/OpenShores` as well as `OpenShores`).
- **Public server blocked with unsigned mods:** Unsigned mods and **Dev Mod Folders** are local-only (Preview and allowlisted RFC1918 private IPv4 servers). Disable unsigned mods and remove dev folders under **Tools › Mods… › Advanced** before joining a public multiplayer server.
- **Mod marked broken:** Check the error message on that mod's row in **Tools › Mods…** (usually a missing file, SHA-256 mismatch, or invalid mod.json manifest). For **Dev Mod Folders**, rebuild and click **Validate & Reload All** under **Tools › Mods… › Advanced**.

See [Mods and Play with Mods](mods.md) for details.

## Bug reports

Open the ship that reproduces the issue and choose **Help › Copy Diagnostics…**. Review the copied text, then add what you did, what happened, and what you expected. See [Try a build](../try-a-build.md) for details. Drydock never sends anything automatically.

## Unsupported

- Buildings: Drydock is for spacecraft only.
- macOS: Builds are available for Windows and Linux only.
- Finalizing without OpenShores: The final step always runs in the game.
