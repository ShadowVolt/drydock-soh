# Drydock

Drydock is a free ship designer for the game Shores of Hazeron, made for use with OpenShores. You make a full ship in it, from the first shape to a file that the game can open. At the end, you open that file in the designer of the game and finalize it there.

Drydock is usable by anyone. You do not need experience with 3D programs. If you have it, you will know many of the tools and keys, because they follow Blender.

<!-- Picture: the Drydock window with a finished ship of our own on the Model tab. Wide, for the top of this page. -->

[Download](#download) · [First start](#first-start) · [Getting started](docs/getting-started.md) · [Work with Claude](#work-with-claude-optional) · [Help and bug reports](#help-and-bug-reports)

## Features

- **Hull.** Start with a box, and pull its lines and areas into smooth curves. Or draw a row of cross-sections, and Drydock lays the skin over them. You can change the curves, the sections and most cuts later. Symmetry makes the other half. Reference pictures in the view help you to keep the shape correct.
- **Surface.** Use colors, the textures of the game or your own pictures. Drydock has layers, trim sheets, markings and panel lines, and shows what they cost. You can change a picture in an image program, for example Krita, which is free. Drydock then loads the result.
- **Interior.** Point at a wall and pull: you get a larger room, a bay or a hallway. Add stairs and lifts, and look at the ship one floor at a time. With symmetry on, the room on the other side follows. Drydock can lay the paths for the crew. Tools for doors, landing gear and turrets make the parts that move.
- **Library.** Drydock comes with a set of furniture. Keep your own things, doors and full rooms in a library, and put them in each ship.
- **Preview.** In Preview you walk through the ship by the rules of the game. You sit at its stations, fly it, give orders to the crew, and fire its weapons at a second ship.
- **Systems.** Set the volumes and the modules, and see at once how the ship changes.
- **Checks.** Drydock does the checks of the game while you work. It also looks for places where the crew cannot walk.
- **Finalize.** Drydock writes a copy for the game. Your design stays as it is.

<!-- Pictures: four small ones in a row. A hull in edit mode; the Surface tab with a texture and its layers; a room cut open on the Interior tab; Preview at the helm. -->

You can also import models in the OBJ, glTF and STL formats, for example from Blender.

At this time, Drydock is for spacecraft only, not for buildings.

## Download

**[Newest version](https://github.com/ShadowVolt/drydock-soh/releases/latest)**

| System | File | Description |
|---|---|---|
| Windows 10 or later, 64-bit | `Drydock-<version>-setup.exe` | Asks for the folder, then installs Drydock for you alone. You do not have to be an administrator. **Recommended.** |
| Windows 10 or later, 64-bit | `Drydock-<version>-win.zip` | Installs nothing. Extract all of it into a folder, then start `Drydock.exe`. |
| Linux, 64-bit | `Drydock-<version>-linux.AppImage` | One file. Make it executable, then start it. |
| Linux, 64-bit | `Drydock-<version>-linux.tar.gz` | Extract it, then start `drydock` in its folder. |

The Linux version is not yet tested on a usual Linux computer. If you try it, tell us how it goes. If it does not start:

- **AppImage:** some systems, for example Ubuntu 22.04 and later, do not have the FUSE 2 library that an AppImage uses. Install it (`libfuse2` on Ubuntu 22.04, `libfuse2t64` on Ubuntu 24.04), or start the file in a terminal with `--appimage-extract-and-run`.
- **tar.gz:** Ubuntu 24.04 blocks the sandbox of the program. Use the AppImage, or start `./drydock --no-sandbox` in a terminal.

Download Drydock only from this page. You do not need an account, and you do not need the game to design a ship.

## First start

Drydock is not signed. A signature costs money each year, and Drydock is free. Thus Windows does not know who made it, and shows a warning the first time.

1. Start the file `Drydock-<version>-setup.exe`.
2. A blue window can come, with the title **Windows protected your PC**. Click **More info**.
3. Make sure that the name of the app is the name of the file that you downloaded. Click **Run anyway**.

   <!-- Pictures: the blue SmartScreen window two times, before and after "More info", with a mark on the place to click. -->

4. The window of the installer opens and shows a folder. Keep this folder, or click **Browse...** to select a different one. Then click **Install**.
5. Drydock installs and then starts. After this, start it from the Start menu.

When you install a newer version, the installer does not ask for the folder. Drydock stays where it is.

**Blocked download:** if the browser stops the download, open its list of downloads, and select the option to keep the file. The words are different in each browser.

**No Run anyway button:** Windows or the administrator of the computer does not permit apps that are not signed. On some computers with Windows 11, a function with the name Smart App Control does this. It has no exception for one app. We do not tell you to switch off your protection for Drydock.

At the first start, Drydock shows the start page with a few settings. There you can set the units, the mouse and the daily look for a newer version, and open the guide.

**Removal:** use the Windows settings, under Apps. Your designs stay, and so do other files that you put in the folder of Drydock. The settings folder `%APPDATA%\Drydock` also stays, because it can hold copies of designs that you did not save.

## First ship

[Getting started](docs/getting-started.md) helps you to build a small ship of your own. At the end, you fly it in Preview. A different page tells you how to [make a ship ready for the game](docs/guide/ready-for-the-game.md). The getting-started guide is also in the app: **Help › Getting-Started Guide**. It needs no internet connection there.

After that:

- **In the app,** press Shift+F1 for the [Building Guide](docs/building-guide.md), with the steps for a full ship of your own. Press F1 for all the keys, and F3 to find a command by its name.
- [The Drydock guide](docs/guide/README.md): a page for each task, and a list of problems. It is also in the app, under Help.
- [Texturing](docs/texturing.md): how to give a ship its surface.
- [Blender workflow](docs/blender-workflow.md): how to make a hull in Blender and import it.

## Work with Claude (optional)

All of Drydock operates without an AI. If you use Claude Code, you can let it work on the ship that you have open. You see each change, and Ctrl+Z takes it back.

- You use your own Claude Code and your own account. Drydock contains no AI and sells none.
- Nothing connects until you switch it on.
- Run Claude in the Drydock window with [the Claude pane](docs/claude-pane.md), or [connect the Claude app or a terminal](docs/claude-tools.md#connect-claude-code-to-the-app).

<!-- Picture: Drydock with the Claude pane below a ship. -->

## Privacy

Drydock does not send your ships, your logs or data about how you use it. There is no account.

Once a day at most, Drydock asks GitHub if there is a newer version. GitHub then sees your internet address, as for each download. You can switch this off on the start page or in Preferences. If there is one, the button **Download Drydock** shows at the right end of the tab strip. Drydock installs nothing without your click.

If you use Claude, Claude Code sends what it reads about your ship to Anthropic.

## Help and bug reports

- **Problems:** look at the [list of problems](docs/guide/README.md#problems) first.
- **Bug reports:** open the ship that shows it, and use **Help › Copy Diagnostics…**. Read the text, copy it, and put it in your report. [Try a build](docs/try-a-build.md#report-contents) tells you what else helps.

**[Bug reports](https://github.com/ShadowVolt/drydock-soh/issues)** are on GitHub.

## Build from source

Drydock is open source. [Build and change Drydock](docs/development.md) tells you how to build it, test it and find your way in the code.

## Licenses and credits

Drydock is under the [MIT license](LICENSE). Some of its rules are ported from the source of Shores of Hazeron, and it contains textures, pictures and models of the game. These are under the Shores of Hazeron License. Drydock also contains fonts, icons and code of other projects. [NOTICE](NOTICE) has all the licenses.

Drydock is an unofficial tool. It is not affiliated with OpenShores or with Hazeron Freehold LLC.

Thank you to:

- David Hoeft ("Haxus"), who created Shores of Hazeron, and Hazeron Freehold LLC, for the release of its source.
- OpenShores, the community that keeps the game alive.
- The authors of the [OpenShores wiki](https://wiki.openshores.net/wiki/Designer) (CC BY-SA 4.0). The checks follow its guidance for designers.
- [Lucide](https://lucide.dev) and Feather, for the icons.
