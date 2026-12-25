# Building Guide and usage log

The Building Guide is a panel in the window of a design. It has the steps for a full ship, from the first reference pictures to the test in the game. You can use all of Drydock without it.

If you are new to Drydock, first read [Getting started](getting-started.md). That page makes one small ship. The Building Guide is for a ship of your own. It tells you what comes next, and leaves the design to you.

<!-- Picture: a design with the Building Guide open on a step. Labels: the stage and the number of the step, the facts, the check box, Back and Next. -->

## Open and close the panel

Press **Shift+F1**, or use **Help › Building Guide**. The same key closes the panel. The key does not operate while you type in a text field.

The panel stays open on all the workspace tabs. If it is open, it is also open in each new design.

## Steps

There are 30 steps in 8 stages:

1. Plan the ship
2. Shape the hull
3. Choose the colors and materials
4. Make the textures
5. Lay out the inside
6. Furnish, crew and light it
7. Fit the systems
8. Fly it

**Next** and **Back** go through the steps. **All Steps** shows the full list, where you can go to any step. Some steps have the word *Optional*, because many ships do not need them. The first time that you open the panel on a design, it shows the first step that you did not mark and that is not optional.

Each step tells you:

- what to do
- when you are done
- where to find it in Drydock
- for some steps, why.

**This design now** shows facts of your ship for the step, for example the number of triangles or the part of the memory limit that you use. The facts are only information. They do not complete a step.

**Sequence.** Nothing is locked. You can do the steps in a different sequence, or not do them.

## Mark a step

Select **I have done this step**. Only you do this. Drydock does not do it for you, and Claude has no tool for it.

- Each mark is one undo step. Ctrl+Z takes it back.
- The marks are in the `.SoH` file, in [Drydock's notes](guide/lost-work.md). If you give the file to other persons, they can see which steps are done. The final copy for the game has no notes.
- If Drydock cannot read the notes of a design, you cannot mark a step. The panel tells you why.

## Notes

Each step has a field for your own notes, with a maximum of 4,000 characters.

- The notes stay on your computer. They are not in the ship, and Claude does not get them from the panel.
- Save the design to keep them. Until the first save, the notes of a new design stay only while its tab is open.
- Drydock finds the notes by the folder and the name of the design. After Save As, they go with the new file. If you move or rename the file outside Drydock, the panel does not find them.

## Claude

Claude uses the same steps. If the panel is open, Claude can see which step you are on and which steps you marked. Thus you can ask: "Help me with this step."

To run Claude in the Drydock window, refer to [Claude pane](claude-pane.md).

## Usage log

The usage log records how the work on one ship goes: which steps take time, and what you and Claude do in them. Use it to compare two ships, or to see where the time goes.

**Default.** The log is off until you start it. It is only for the design where you start it. It stays on your computer. Drydock never sends it.

### Start the log

1. Open the Building Guide.
2. Open **Usage log**, below the step.
3. If you want, type a name for the log.
4. Click **Start Logging This Build**.

The log continues when you open the design again on a different day. After Save As, it continues with the new file.

### Log contents

| Record | Contents |
|---|---|
| The start | The version of Drydock and of the steps, the type of operating system, a random number for the log, and the name that you typed |
| Each step | When you opened it, how long it was open, how long you worked in it, and if you marked it, skipped it or left it |
| The ship at the end of a step | The number of parts and triangles, the size of the design, the hull volume and the number of problems |
| Your edits | The type of each edit and how many, for example "4 moves". Also the number of undos and redos |
| Each call of Claude | The name of the tool, if it was successful, its duration, the size of the answer, if it changed the design, and the problems that it added and removed |
| Tokens | The number of tokens that Claude used, for each model |

Each record also has its time. Work time stops when there is no edit and no call for 5 minutes.

**Tokens** come only from Claude in the [Claude pane](claude-pane.md). Claude Code counts them and gives the numbers to Drydock on your computer. If you have your own telemetry settings for Claude Code, Drydock does not change them, and the log has no tokens. A number that Drydock does not know shows as "unknown", and not as zero.

### Excluded data

- What you write to Claude, what Claude answers, and the text in the terminal.
- What a tool of Claude gets or gives. Only its name and the size of its answer are recorded.
- The names of ships, files, folders and accounts.
- Logins, keys and passwords.
- Shapes, pictures and textures.

The name that you type for the log is the only free text in it. If the ship is a secret, do not use its name there.

### Log location

Click **Show Log File** in the panel. The logs are in the `usage` folder of the settings folder of Drydock: `%APPDATA%\Drydock\usage` on Windows and `~/.config/Drydock/usage` on Linux. Each log is one text file with the ending `.jsonl` and a random name. You can open it in a text editor.

The file builds.json in the same folder tells Drydock which log is for which design. It holds the folders and the names of your designs. If you give a log to a different person, give only the `.jsonl` file.

### Stop or delete the log

- **Turn Logging Off** stops the log and keeps the file. **Turn Logging On** continues it.
- **Delete Log…** deletes the file. Drydock asks you first. You cannot get the log back. The ship and your notes stay.
- If you closed a new design and did not save it, the panel cannot find its log again. Close Drydock and delete the file from the `usage` folder. To delete all the logs, delete the full folder.
