# Try a build of Drydock

Drydock is a beta version. This page tells you what to know before you use it for your own ships, and what makes a report helpful. Anyone can try it and send a report. You do not have to know how to write programs.

To get Drydock and start it, refer to [Download](../README.md#download) and [First start](../README.md#first-start).

## Notes

- **Safe copies.** Make a copy of each design, and work on the copy. A beta version can have faults that damage a file.
- **Differences from the game.** Preview follows the rules of the game, but [some things are different](guide/preview.md#differences-from-the-game). Try a finished ship in the game before you rely on it.
- **Limits.** The Linux version is not yet tested on a usual Linux computer. The guide has a list of [what Drydock cannot do yet](guide/app-problems.md#unsupported).
- **Sharing.** You can pass Drydock on. It is best to give the address of the download page, because the newest version is there. If you give the files, give the full package, with its licenses.

## Tests

1. Do the [getting-started guide](getting-started.md) from the start to the end. Write down each place where you had to stop and think, or where the guide and the window did not agree. This is the most helpful test of all.
2. Then do your usual work: open a copy of a ship that you know, and change something that you always wanted to change.

## Report topics

Report all of these:

- **Faults.** Drydock stops, shows an error, or does something wrong.
- **Differences from the game.** Drydock shows a ship in one way, and the game shows it in a different way. Or Drydock finds no problem, and the game refuses the ship.
- **Lost work.** Always report this, also if you got the work back.
- **Unclear parts.** You did not find something, or you did not understand a word. This is not your fault. It is a fault in Drydock.
- **Slow parts.** Tell what you did and approximately how long it took.

Look at the [list of problems](guide/README.md#problems) first. If your problem is there, a report helps only if it stops your work.

## Report contents

Write one report for each problem. Put in it:

1. **Steps,** from a point that others can reach. For example: "New design. Add a box. Press Ctrl+B. Type 0.1."
2. **Result.** Copy the words of an error. Do not describe them.
3. **Expected result.**
4. **Frequency,** when you do the same steps again: always, sometimes or one time only.
5. **Diagnostics.** Open the design that shows the problem, then use **Help › Copy Diagnostics…**. Read the text, click **Copy to Clipboard**, and paste it into the report. The text has the version, so you do not have to look for it. Refer to [Bug reports](guide/app-problems.md#bug-reports).
6. **Picture of the window,** if the problem is something that you can see. For a movement, make a short video.
7. **Design,** if you can share it. A small design that shows the same problem is better than a large one.

If you do not have all of this, send the report without it. A short report is better than none.

An example:

> **The box disappears after a bevel.** New design. Add a box, 2 m a side. Edit mode, select one edge, Ctrl+B, type 0.1, Enter. The box is gone. I expected a box with one bevel. One Ctrl+Z brings it back. It occurs each time. Diagnostics and a picture are below.

### Private data

Other persons can possibly read your report. Look at each thing that you put in it.

- **The diagnostics** have no names of designs, files or folders, but look at the text of the errors. They give the number of parts of each type in the open design. If the ship is a secret, close it first.
- **A picture of the window** can show the names of your files and ships.
- **A `.SoH` file** holds the full ship. It also holds the names of your rooms and parts, and the steps that you marked in the Building Guide.
- **`core-failure.json`** in the settings folder holds parts of a design. Send it only if a developer of Drydock asks for it, and if you can share that design.
- **The usage log** is only for persons who want to share how their work went. Refer to [Usage log](building-guide.md#excluded-data).

Drydock sends none of these. A report goes only where you send it.

## Report address

**[Bug reports](https://github.com/ShadowVolt/drydock-soh/issues)** are on GitHub.
